# A made-up file.
CC ?= gcc
CFLAGS := -Wall -O2 $(EXTRA)
SRCS = $(wildcard src/*.c) \
	main.c
OBJS = $(patsubst %.c,%.o,$(SRCS:.x=.c)) # the objects
export PATH := $(PATH):/bin

include config.mk
-include $(DEPS)

.PHONY: all clean
.DEFAULT_GOAL := all

all: build/app | build

build/app: $(OBJS)
	@echo "Linking $@ for $$USER"
	$(CC) $(CFLAGS) -o $@ $^

%.o: %.c shop.h
	-$(CC) -c $< -o "$@"

ifeq ($(OS),Windows_NT)
  EXT = .exe
else ifdef DEBUG
  CFLAGS += -g
endif

debug: CFLAGS += -g
debug: all

clean:
	@for f in $(OBJS); do \
		if [ -f "$$f" ]; then rm "$$f"; fi; \
	done
	rm -rf build # all of it

define HELP
usage: make $(info text)
endef

NAME != uname -s
