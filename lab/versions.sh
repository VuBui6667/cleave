#!/usr/bin/env bash
# `lift` with other versions of PostgreSQL, each in a world of its own: once
# whole, once with the command killed after the decision, and once a `pg_dump -j`.
# lab/versions.sh TAG... for tags of the image postgres, such as 14 or 18-alpine
cd "$(dirname "$0")" || exit
for tag; do
    ./clean.sh world; POSTGRES=$tag ./world.sh 2>&1 | tail -n 1
    ./lift.sh "with-$tag"; ./lift.sh "with-$tag-given" given; ./parallel.sh "with-$tag-parallel"
done
