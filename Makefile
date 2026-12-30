# make && sudo make install
# make check                 runs all the tests
# make install ALIAS=calc    also installs it under a second name
# DESTDIR and PREFIX are as usual; make uninstall takes the same options

PREFIX ?= /usr/local
ALIAS ?=
APP = io.github.solesoul.Surd
BINDIR = $(DESTDIR)$(PREFIX)/bin
APPDIR = $(DESTDIR)$(PREFIX)/share/applications
ICONDIR = $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps

all:
	cargo build --release --locked

check:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked
	desktop-file-validate data/$(APP).desktop
	tests/window.sh

install:
	install -Dm755 target/release/surd "$(BINDIR)/surd"
	install -Dm644 data/$(APP).desktop "$(APPDIR)/$(APP).desktop"
	install -Dm644 data/$(APP).svg "$(ICONDIR)/$(APP).svg"
	@if [ -n "$(ALIAS)" ]; then \
		if [ -e "$(BINDIR)/$(ALIAS)" ] && [ "$$(readlink "$(BINDIR)/$(ALIAS)")" != surd ]; then \
			echo "$(BINDIR)/$(ALIAS) is another program, so it was left as it is"; exit 1; \
		fi; \
		ln -sf surd "$(BINDIR)/$(ALIAS)"; \
	fi

uninstall:
	rm -f "$(BINDIR)/surd" "$(APPDIR)/$(APP).desktop" "$(ICONDIR)/$(APP).svg"
	@if [ -n "$(ALIAS)" ] && [ "$$(readlink "$(BINDIR)/$(ALIAS)")" = surd ]; then \
		rm -f "$(BINDIR)/$(ALIAS)"; \
	fi

.PHONY: all check install uninstall
