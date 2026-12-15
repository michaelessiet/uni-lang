CC ?= cc
CFLAGS ?= -O2

list: list.c
	$(CC) $(CFLAGS) -o $@ $< $$(pkg-config --cflags --libs gtk4) -lm
	strip $@
