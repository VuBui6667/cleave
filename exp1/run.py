#!/usr/bin/env python3
"""Experiment 1: does an open psql transaction survive being moved to a copy of its machine?
usage: run.py base|lift|noguard|late [TAG]   (OUT = image directory). Prints one JSON line of results.
  base: no fork    lift: owner set while both machines are frozen
  noguard: as lift, but packets from the machine that is not the owner are let out
  late: owner set 2 s after both machines run again
Use ./isolated.sh to run several at once."""
import hashlib, json, os, queue, re, socket, subprocess as sp, sys, threading, time
os.chdir(os.path.dirname(os.path.abspath(__file__)))
OUT, MODE = os.environ['OUT'], sys.argv[1]
W = f'{OUT}/run-{MODE}' + ''.join(sys.argv[2:3]); os.makedirs(W, exist_ok=True)
T0 = time.time(); R = {'mode': MODE}
def log(*a): print(f'[{time.time()-T0:7.2f}]', *a, file=sys.stderr, flush=True)
def sh(c, ok=False): return sp.run(c, shell=True, check=not ok, capture_output=ok, text=True)

def net_down():
    sh('./flowctl detach; ip netns del c; ip link del h0; ip link del tapA; ip link del tapB', ok=True)
def net_up():
    net_down()
    sh('''set -e
    ip netns add c; ip link add h0 type veth peer name c0; ip link set c0 netns c
    ip addr add 10.9.0.1/24 dev h0; ip link set h0 up
    ip -n c addr add 10.9.0.2/24 dev c0; ip -n c link set c0 up; ip -n c link set lo up
    ip -n c route add default via 10.9.0.1
    for t in tapA tapB; do ip tuntap add $t mode tap; ip link set $t address 02:00:00:00:00:01
      echo 0 > /proc/sys/net/ipv4/conf/$t/rp_filter; ip link set $t up; done
    echo 0 > /proc/sys/net/ipv4/conf/all/rp_filter; echo 1 > /proc/sys/net/ipv4/ip_forward
    ip addr add 10.0.0.1/24 dev tapA
    ip neigh replace 10.0.0.2 lladdr 02:00:00:00:00:02 nud permanent dev tapA''')

class VM:
    def __init__(s, name, incoming=None):
        s.name = name; q = f'{W}/{name}.qmp'
        for f in (q,): 
            if os.path.exists(f): os.unlink(f)
        cmd = ['qemu-system-x86_64','-machine','pc,accel=tcg','-cpu','max','-smp','1','-m','512',
          '-nodefaults','-display','none','-kernel',f'{OUT}/vmlinuz','-initrd',f'{OUT}/guest.gz',
          '-append','console=ttyS0 quiet panic=-1','-serial',f'file:{W}/{name}.log',
          '-netdev',f'tap,id=n,ifname=tap{name},script=no,downscript=no',
          '-device','virtio-net-pci,netdev=n,mac=02:00:00:00:00:02','-qmp',f'unix:{q},server=on,wait=off']
        if incoming: cmd += ['-incoming', incoming, '-S']
        s.p = sp.Popen(cmd, stderr=open(f'{W}/{name}.err','w'))
        for _ in range(200):
            try: s.k = socket.socket(socket.AF_UNIX); s.k.connect(q); break
            except OSError: time.sleep(.05)
        s.f = s.k.makefile('r'); s.f.readline(); s.q('qmp_capabilities')
    def q(s, cmd, **a):
        s.k.sendall(json.dumps({'execute':cmd,'arguments':a}).encode()+b'\n')
        while True:
            m = json.loads(s.f.readline())
            if 'error' in m: raise RuntimeError(m)
            if 'return' in m: return m['return']

class Sess:
    """One psql process on one TCP connection."""
    def __init__(s, name):
        s.name, s.n, s.q, s.raw = name, 0, queue.Queue(), []
        s.p = sp.Popen(['ip','netns','exec','c','psql','-XqAt','-v','ON_ERROR_STOP=0','-h','10.0.0.2',
            '-U','postgres','postgres'], stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.STDOUT, text=True, bufsize=1)
        threading.Thread(target=s.rd, daemon=True).start()
        s.pid, s.port = map(int, s('select pg_backend_pid(), inet_client_port()', 60)[0].split('|'))
    def rd(s):
        for l in s.p.stdout: s.q.put((time.time(), l.rstrip('\n')))
        s.q.put((time.time(), None))
    def send(s, sql):
        s.n += 1
        try: s.p.stdin.write(f"{sql};\n\\echo END{s.n}\n"); s.p.stdin.flush()
        except OSError: pass
        return s.n
    def wait(s, n, t=20):
        r, end = [], time.time()+t
        while True:
            try: _, l = s.q.get(timeout=max(0, end-time.time()))
            except queue.Empty: raise TimeoutError(f'{s.name}: silent, got {r[-2:]}')
            if l is None: raise ConnectionError(f'{s.name}: psql ended, got {r[-3:]}')
            if l == f'END{n}':
                if any('connection' in x for x in r): raise ConnectionError(f'{s.name}: {r[-3:]}')
                return r
            r.append(l)
    def __call__(s, sql, t=20): return s.wait(s.send(sql), t)

class Pinger(threading.Thread):
    """Sends a small query over and over; the longest wait is the silence a client sees."""
    def __init__(s, name): super().__init__(daemon=True); s.s = Sess(name); s.lat = []; s.err = None; s.go = True; s.start()
    def run(s):
        try:
            while s.go: t = time.time(); s.s('select 1', 15); s.lat.append((time.time()-t, t)); time.sleep(.01)
        except Exception as e: s.err = repr(e)
    def res(s): 
        s.go = False; s.join(20); l = sorted(x for x,_ in s.lat)
        return {'n':len(l),'median_ms':round(l[len(l)//2]*1e3,1),'max_ms':round(l[-1]*1e3,1),'error':s.err}

def own(x, who): sh(f'./flowctl own 10.9.0.2 {x.port} 5432 {who}')
def attempt(key, f):
    t = time.time()
    try: R[key] = f()
    except Exception as e: R[key] = f'FAILED {type(e).__name__}: {e}'
    R[key+'_s'] = round(time.time()-t, 2); log(key, R[key], R[key+'_s'], 's')

N = int(os.environ.get('ROWS', 400000))
COPY = f"copy (select g, md5(g::text), case when g%2000=0 then pg_sleep(0.05) end from generate_series(1,{N}) g) to stdout"
def want():
    h = hashlib.md5()
    for g in range(1, N+1): h.update(f"{g}\t{hashlib.md5(str(g).encode()).hexdigest()}\t{'' if g%2000==0 else chr(92)+'N'}\n".encode())
    return h.hexdigest()
def stream_result(c, n):
    r = c.wait(n, 40); h = hashlib.md5()
    for l in r: h.update((l+'\n').encode())
    return {'rows': len(r), 'identical': h.hexdigest() == want()}

vms = []
try:
    net_up(); a = VM('A'); vms.append(a); log('booting A')
    sh(f'./flowctl attach tapA tapB {0 if MODE=="noguard" else 1}')
    for i in range(240):
        if sh('ip netns exec c pg_isready -q -h 10.0.0.2 -t 1', ok=True).returncode == 0: break
        time.sleep(.5)
    else: raise SystemExit('guest never came up: '+open(f'{W}/A.log').read()[-1500:])
    log('postgres up')
    k = Sess('keep'); k('create table t(id int primary key, v text); insert into t select g, g from generate_series(1,1000) g')
    s = Sess('txn')
    s("begin"); s("select count(*) from t"); s("insert into t values (5000,'written before the fork')")
    s("create temp table mine as select 'temp' as x"); s("prepare p as select v from t where id=$1")
    xid = s('select pg_current_xact_id()')
    alter = Sess('alter'); an = alter.send('alter table t add column c int')
    c = Sess('stream'); cn = c.send(COPY)
    pa, pb = Pinger('ping-stays'), Pinger('ping-moves')
    time.sleep(3); log('stream lines before fork', c.q.qsize()); R['stream_rows_before_fork'] = c.q.qsize()
    R['alter_blocked_before'] = alter.q.empty()
    if MODE != 'base':
        sock = f'unix:{W}/mig'; b = VM('B', sock); vms.append(b)
        a.q('migrate-set-parameters', **{'max-bandwidth': 4<<30, 'downtime-limit': 300})
        t = time.time(); a.q('migrate', uri=sock)
        while (m := a.q('query-migrate')).get('status') != 'completed':
            if m.get('status') == 'failed': raise RuntimeError(m)
            time.sleep(.005)
        while b.q('query-status')['status'] == 'inmigrate': time.sleep(.005)
        R['fork_total_s'] = round(time.time()-t, 2); R['qemu_downtime_ms'] = m.get('downtime')
        moved = (s, c, pb.s)
        if MODE != 'late':
            for x in moved: own(x, 'B')              # both machines are frozen here
        b.q('cont'); a.q('cont')
        if MODE == 'late':
            time.sleep(2)
            for x in moved: own(x, 'B')
        log('forked', R['fork_total_s'], 's; qemu downtime', m.get('downtime'), 'ms')
        # on A, end the moved sessions: the lock goes and ALTER can run
        attempt('A_kill_moved', lambda: k(f'select pg_terminate_backend({s.pid}), pg_terminate_backend({c.pid}), pg_terminate_backend({pb.s.pid})'))
        attempt('alter_on_A', lambda: alter.wait(an, 30) or 'done')
        attempt('A_rows', lambda: k('select count(*), count(*) filter (where id=5000) from t'))
        attempt('A_marker', lambda: k("insert into t values (6000,'only on A') returning id"))
        time.sleep(2)
    attempt('txn_same_backend', lambda: s('select pg_backend_pid(), inet_client_port()') == [f'{s.pid}|{s.port}'])
    attempt('txn_same_xid', lambda: s('select pg_current_xact_id()') == xid)
    attempt('txn_state', lambda: s('select x from mine') + s('execute p(5000)'))
    attempt('txn_commit', lambda: s('commit') or 'committed')
    attempt('txn_after', lambda: s("select count(*), count(*) filter (where id=5000), count(*) filter (where id=6000) from t"))
    attempt('stream', lambda: stream_result(c, cn))
    R['ping_stays'], R['ping_moves'] = pa.res(), pb.res()
    R['ports'] = sh("ip netns exec c ss -tnH state established dst 10.0.0.2 | wc -l", ok=True).stdout.strip()
    R['stat'] = json.loads(sh('./flowctl stat', ok=True).stdout)
    print(json.dumps(R))
finally:
    for v in vms: v.p.kill(); v.p.wait()
    net_down()
