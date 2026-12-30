F="-std=gnu11 -w -ffp-contract=off -I../libm -fno-builtin"
for o in O0 O3; do rm -rf b$o; mkdir -p b$o; (cd b$o; for f in ../libm/*.c ../cprobe.c; do cc -$o $F -c $f 2>&1 | grep error: | head -3; done; cc *.o -lm -o ../c$o 2>&1 | head -5); done
