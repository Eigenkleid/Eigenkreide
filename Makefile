# SPDX-License-Identifier: MPL-2.0
.DEFAULT_GOAL := help

VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
SYSTEM := $(shell uname -s)
MACHINE := $(shell uname -m)
# Your own values, for example SIGN and NOTARY_PROFILE; git ignores the file.
-include local.mk
PREFIX ?= $(HOME)/.local
# The identity for codesign; "-" is a signature without an identity.
SIGN ?= -
# The name of a keychain profile, which "xcrun notarytool store-credentials" makes.
NOTARY_PROFILE ?=
# The maintainer ("Name <address>") of the .deb package.
MAINTAINER ?=
ARGS ?=
DIST := target/dist
PROGRAM := target/release/eigenkreide
COMMAND := target/release/eigenkleid

# Cargo needs a complete path. Without a value here, the build uses the submodule.
SUBMODULE := vendor/Eigenkleid
ifneq ($(origin EIGENKLEID_DIR),undefined)
override EIGENKLEID_DIR := $(abspath $(EIGENKLEID_DIR))
export EIGENKLEID_DIR
endif
HEADERS := target/release/include/Eigenkleid
ROOT_TEXT := $(or $(EIGENKLEID_DIR),$(SUBMODULE))/cli/matlabroot.txt

# "make fetch" downloads into this folder; with OFFLINE=1 a build uses only it.
DOWNLOADS := $(CURDIR)/target/downloads
OFFLINE ?=
INSTALLED ?=
export EIGENKREIDE_INSTALLED := $(INSTALLED)
ifneq ($(OFFLINE),)
export EIGENKREIDE_DOWNLOADS := $(DOWNLOADS)
export CARGO_NET_OFFLINE := true
endif

# The place of icons for a desktop of Linux.
ICONS := share/icons/hicolor
NOTICES := THIRD-PARTY-NOTICES.txt
MAN := share/man/man1
NAME := eigenkreide-$(VERSION)
IMAGE := $(DIST)/$(NAME)-image
ifeq ($(SYSTEM),Darwin)
PACKAGE := $(DIST)/Eigenkreide-$(VERSION)-macos-$(MACHINE).dmg
else
PACKAGE := $(DIST)/$(NAME)-linux-$(MACHINE).tar.gz
endif

# The check for Linux does not compile Eigenkleid, so it gives Cargo the results of that build.
LINUX := x86_64-unknown-linux-gnu
# The Rust of rustup; the one of Homebrew has no parts for Linux.
RUSTUP = $(dir $(shell rustup which --toolchain stable cargo))
SHIM := target.$(LINUX).eigenkleid

.PHONY: help sources fetch upgrade app bundle tree test-install build run test fmt lint linux check package notarize install icon mcp clean

help: ## Show this text
	@echo "Eigenkreide $(VERSION): make <target>"
	@echo
	@awk -F ':.*## ' '/^[a-z-]+:.*## / { sub(/:.*/, "", $$1); printf "  %-12s %s\n", $$1, $$2 }' Makefile
	@echo
	@echo "Settings:"
	@echo "  ARGS=...          arguments for run, for example: make run ARGS=\"--empty .\""
	@echo "  EIGENKLEID_DIR=.. folder of the Eigenkleid sources (default: $(SUBMODULE))"
	@echo "  OFFLINE=1         build without a network, after make fetch"
	@echo "  INSTALLED=...     parts to take from this computer: pcre2,miniz,miniaudio"
	@echo "  PREFIX=...        folder for install (now: $(PREFIX))"
	@echo "  SIGN=...          identity for the signature of the macOS package (default: none)"
	@echo "  NOTARY_PROFILE=.. keychain profile of notarytool, for notarize"
	@echo "  MAINTAINER=...    maintainer of the .deb package, for example: Name <address>"
	@echo
	@echo "The file local.mk can have the settings, for example: SIGN = Developer ID Application: ..."

sources:
ifeq ($(EIGENKLEID_DIR),)
	@test -f $(SUBMODULE)/CMakeLists.txt || git submodule update --init $(SUBMODULE)
	@! git submodule status $(SUBMODULE) | grep -q '^+' || \
	  echo "Note: $(SUBMODULE) is not at the pinned commit. To get that commit: git submodule update"
endif

fetch: sources ## Download all that a build needs, for OFFLINE=1
	cargo fetch --locked
	cmake -S crates/eigenkleid-sys/shim -B target/fetch -DCMAKE_BUILD_TYPE=Release -DFETCHCONTENT_BASE_DIR="$(DOWNLOADS)" \
	  -DEIGENKLEID_DIR="$(abspath $(or $(EIGENKLEID_DIR),$(SUBMODULE)))"

build: sources ## Build target/release/eigenkreide and the command-line program target/release/eigenkleid
	cargo build --release

upgrade: ## Move the pin to the newest Eigenkleid and build the program with it
	git submodule update --init --remote $(SUBMODULE)
	cargo build --release
	@git --no-pager diff --submodule=log $(SUBMODULE)
	python3 packaging/homebrew/release.py --pins
	@echo "Next: make check, then commit $(SUBMODULE) and Formula."

run: sources ## Build and start the program
	cargo run --release -- $(ARGS)

test: sources ## Run all tests
	cargo test --workspace

fmt: ## Format the Rust code
	cargo fmt --all

lint: sources ## Look for problems with clippy; a warning is an error
	cargo clippy --workspace --all-targets -- -D warnings

linux: ## Look for problems in the Rust code for Linux, also on macOS; needs rustup
	mkdir -p target/linux
	touch target/linux/notices.txt
	PATH="$(RUSTUP):$(PATH)" cargo clippy --workspace --all-targets --target $(LINUX) --target-dir target/linux \
	  --config '$(SHIM).rustc-link-lib=[]' --config '$(SHIM).rustc-env.OUT_DIR="$(CURDIR)/target/linux"' \
	  $(foreach v,VERSION COMMIT HDF5,--config '$(SHIM).rustc-env.EIGENKLEID_$(v)=""') -- -D warnings

check: ## Do this before a commit: format check, lint and tests
	cargo fmt --all --check
	python3 packaging/homebrew/release.py --check
	$(MAKE) lint
	$(MAKE) test

app: build ## Make target/dist/Eigenkreide.app for this Mac, without a certificate; only on macOS
	@test "$(SYSTEM)" = Darwin || { echo "Only for macOS"; exit 1; }
	rm -rf target/dist/Eigenkreide.app
	$(MAKE) bundle APP=target/dist/Eigenkreide.app SIGN=-
	@echo "The application is target/dist/Eigenkreide.app"

# The application in APP. The command-line program is in Resources, because its folder "lib" has no code.
bundle:
	mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources/eigenkleid-root
	mkdir -p $(APP)/Contents/Resources/bin $(APP)/Contents/Resources/lib/eigenkleid
	sed -e 's/@VERSION@/$(VERSION)/' -e "s/@SYSTEM@/$$(sw_vers -productVersion | cut -d. -f1).0/" \
	  packaging/Info.plist > $(APP)/Contents/Info.plist
	cp $(PROGRAM) $(APP)/Contents/MacOS/
	cp $(COMMAND) $(APP)/Contents/Resources/bin/
	ln -s eigenkleid $(APP)/Contents/Resources/bin/ek
	cp $(ROOT_TEXT) $(APP)/Contents/Resources/lib/eigenkleid/
	mkdir -p $(APP)/Contents/include
	cp -R $(HEADERS) $(APP)/Contents/include/
	cp packaging/eigenkleid-root.txt $(APP)/Contents/Resources/eigenkleid-root/README.txt
	packaging/icns.sh packaging/icon.png $(APP)/Contents/Resources/Eigenkreide.icns
	$(PROGRAM) --notices > $(APP)/Contents/Resources/$(NOTICES)
	packaging/sign.sh "$(SIGN)" $(APP)

package: build ## Make a package in target/dist: .dmg on macOS; .tar.gz, .deb and .rpm on Linux
ifeq ($(SYSTEM),Darwin)
	rm -rf $(DIST)/$(NAME)-image
	$(MAKE) bundle APP=$(IMAGE)/Eigenkreide.app
	ln -sfn /Applications $(IMAGE)/Applications
	packaging/image.sh $(IMAGE) $(IMAGE)/Eigenkreide.app/Contents/Resources/Eigenkreide.icns $(PACKAGE)
ifneq ($(SIGN),-)
	codesign --force --sign "$(SIGN)" --timestamp $(PACKAGE)
endif
else
	rm -rf $(DIST)/$(NAME)
	$(MAKE) tree PREFIX="$(CURDIR)/$(DIST)/$(NAME)"
	cp README.md LICENSE $(DIST)/$(NAME)/
	tar -C $(DIST) -czf $(PACKAGE) $(NAME)
	@MAINTAINER="$(MAINTAINER)" \
	  python3 packaging/linux.py $(DIST)/$(NAME) $(VERSION) $(MACHINE) $(DIST)
endif
	@echo "The package is $(PACKAGE)"

notarize: ## Make a macOS package that opens on other Macs; needs SIGN and NOTARY_PROFILE
	@test "$(SYSTEM)" = Darwin || { echo "Only for macOS"; exit 1; }
	@test "$(SIGN)" != - && test -n "$(NOTARY_PROFILE)" || { echo "Set SIGN to a certificate \"Developer ID Application\" and NOTARY_PROFILE to a profile of: xcrun notarytool store-credentials"; exit 1; }
	@test -z "$(EIGENKLEID_DIR)" || { echo "A notarized package needs the pinned Eigenkleid, without EIGENKLEID_DIR."; exit 1; }
	@changes=$$(git status --porcelain --ignore-submodules=none) || exit 1; test -z "$$changes" || \
	  { echo "Commit or remove these changes first:"; echo "$$changes"; exit 1; }
	@tags=$$(git ls-remote --tags origin "refs/tags/v$(VERSION)" "refs/tags/v$(VERSION)^{}") || exit 1; \
	  echo "$$tags" | grep -q "^$$(git rev-parse HEAD)" || \
	  { echo "This commit does not have the tag v$(VERSION) at origin: git tag -a v$(VERSION), then git push origin v$(VERSION)"; exit 1; }
	$(MAKE) package
	packaging/notarize.sh "$(NOTARY_PROFILE)" $(PACKAGE)

install: build ## Install eigenkreide, eigenkleid and their short names ekg and ek in PREFIX
	$(MAKE) tree

# The files of an installation, without a build.
tree:
	@for f in ek:eigenkleid ekg:eigenkreide; do p="$(PREFIX)/bin/$${f%:*}"; \
	  if [ -e "$$p" ] && [ "$$(readlink "$$p")" != "$${f#*:}" ]; then echo "$$p is a different program; it stays."; exit 1; fi; done
	mkdir -p "$(PREFIX)/bin" "$(PREFIX)/lib/eigenkleid" "$(PREFIX)/share/eigenkreide/eigenkleid-root" "$(PREFIX)/$(MAN)" \
	  "$(PREFIX)/share/doc/eigenkreide"
	install -m 755 $(PROGRAM) $(COMMAND) "$(PREFIX)/bin/"
ifeq ($(SYSTEM),Darwin)
	codesign --force --sign - --identifier org.eigenkleid.eigenkreide "$(PREFIX)/bin/eigenkreide"
endif
	ln -sfn eigenkleid "$(PREFIX)/bin/ek"
	ln -sfn eigenkreide "$(PREFIX)/bin/ekg"
	install -m 644 $(ROOT_TEXT) "$(PREFIX)/lib/eigenkleid/"
	mkdir -p "$(PREFIX)/include/Eigenkleid/mex"
	install -m 644 $(HEADERS)/mex/*.h "$(PREFIX)/include/Eigenkleid/mex/"
	install -m 644 packaging/eigenkleid-root.txt "$(PREFIX)/share/eigenkreide/eigenkleid-root/README.txt"
	$(PROGRAM) --notices > "$(PREFIX)/share/doc/eigenkreide/$(NOTICES)"
	@for p in $(PROGRAM) $(COMMAND); do n=$${p##*/}; \
	  { cat packaging/$$n.1; $$p --help 2>&1 | sed -e 's/target.release.//' -e 's/-/\\-/g' -e 's/^/\\\&/'; } | gzip -9n > "$(PREFIX)/$(MAN)/$$n.1.gz"; done
	@echo ".so man1/eigenkleid.1" | gzip -9n > "$(PREFIX)/$(MAN)/ek.1.gz"
	@echo ".so man1/eigenkreide.1" | gzip -9n > "$(PREFIX)/$(MAN)/ekg.1.gz"
ifneq ($(SYSTEM),Darwin)
	mkdir -p "$(PREFIX)/share/applications" "$(PREFIX)/$(ICONS)/scalable/apps"
	install -m 644 packaging/eigenkreide.desktop "$(PREFIX)/share/applications/"
	install -m 644 packaging/icon.svg "$(PREFIX)/$(ICONS)/scalable/apps/eigenkreide.svg"
endif

test-install: build ## Test an installation in a temporary folder; opens a window for a moment
	packaging/test-install.sh

icon: ## Make packaging/icon.png again after a change of icon.svg; only on macOS
	sips -s format png packaging/icon.svg --out packaging/icon.png

mcp: build ## Show the command that connects Claude Code to the program
	@echo 'claude mcp add eigenkreide -- "$(CURDIR)/$(PROGRAM)" mcp'

clean: ## Remove all build results; the next build takes some minutes
	cargo clean
