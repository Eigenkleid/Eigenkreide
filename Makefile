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

# Cargo needs a complete path. Without a value here, the build uses the submodule.
SUBMODULE := vendor/EigenKleid
ifneq ($(origin EIGENKLEID_DIR),undefined)
override EIGENKLEID_DIR := $(abspath $(EIGENKLEID_DIR))
export EIGENKLEID_DIR
endif

# The place of icons for a desktop of Linux.
ICONS := share/icons/hicolor
NOTICES := THIRD-PARTY-NOTICES.txt
MAN := share/man/man1
NAME := eigenkreide-$(VERSION)
IMAGE := $(DIST)/$(NAME)-image
APP := $(IMAGE)/EigenKreide.app
ifeq ($(SYSTEM),Darwin)
PACKAGE := $(DIST)/EigenKreide-$(VERSION)-macos-$(MACHINE).dmg
else
PACKAGE := $(DIST)/$(NAME)-linux-$(MACHINE).tar.gz
endif

# The check for Linux does not compile EigenKleid, so it gives Cargo the results of that build.
LINUX := x86_64-unknown-linux-gnu
# The Rust of rustup; the one of Homebrew has no parts for Linux.
RUSTUP = $(dir $(shell rustup which --toolchain stable cargo))
SHIM := target.$(LINUX).eigenkleid

.PHONY: help sources upgrade build run test fmt lint linux check package notarize install icon mcp clean

help: ## Show this text
	@echo "EigenKreide $(VERSION): make <target>"
	@echo
	@awk -F ':.*## ' '/^[a-z]+:.*## / { sub(/:.*/, "", $$1); printf "  %-10s %s\n", $$1, $$2 }' Makefile
	@echo
	@echo "Settings:"
	@echo "  ARGS=...          arguments for run, for example: make run ARGS=\"--empty .\""
	@echo "  EIGENKLEID_DIR=.. folder of the EigenKleid sources (default: $(SUBMODULE))"
	@echo "  PREFIX=...        folder for install (now: $(PREFIX))"
	@echo "  SIGN=...          identity for the signature of the macOS package (default: none)"
	@echo "  NOTARY_PROFILE=.. keychain profile of notarytool, for notarize"
	@echo "  MAINTAINER=...    maintainer of the .deb package, for example: Name <address>"
	@echo
	@echo "The file local.mk can have the settings, for example: SIGN = Developer ID Application: ..."
	@echo "README.md tells how to make a macOS package for other persons."

sources:
ifeq ($(EIGENKLEID_DIR),)
	@test -f $(SUBMODULE)/CMakeLists.txt || git submodule update --init $(SUBMODULE)
	@! git submodule status $(SUBMODULE) | grep -q '^+' || \
	  echo "Note: $(SUBMODULE) is not at the pinned commit. To get that commit: git submodule update"
endif

build: sources ## Build the release program, target/release/eigenkreide
	cargo build --release

upgrade: ## Move the pin to the newest EigenKleid and build the program with it
	git submodule update --init --remote $(SUBMODULE)
	cargo build --release
	@git --no-pager diff --submodule=log $(SUBMODULE)
	@echo "Next: make check, then commit $(SUBMODULE)."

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
	$(MAKE) lint
	$(MAKE) test

package: build ## Make a package in target/dist: .dmg on macOS; .tar.gz, .deb and .rpm on Linux
ifeq ($(SYSTEM),Darwin)
	rm -rf $(DIST)/$(NAME)-image
	mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources
	sed -e 's/@VERSION@/$(VERSION)/' -e "s/@SYSTEM@/$$(sw_vers -productVersion | cut -d. -f1).0/" \
	  packaging/Info.plist > $(APP)/Contents/Info.plist
	cp $(PROGRAM) $(APP)/Contents/MacOS/
	mkdir -p $(APP)/Contents/Resources/eigenkleid-root
	cp packaging/eigenkleid-root.txt $(APP)/Contents/Resources/eigenkleid-root/README.txt
	packaging/icns.sh packaging/icon.png $(APP)/Contents/Resources/EigenKreide.icns
	$(PROGRAM) --notices > $(APP)/Contents/Resources/$(NOTICES)
	packaging/sign.sh "$(SIGN)" $(APP)
	ln -sfn /Applications $(IMAGE)/Applications
	packaging/image.sh $(IMAGE) $(APP)/Contents/Resources/EigenKreide.icns $(PACKAGE)
ifneq ($(SIGN),-)
	codesign --force --sign "$(SIGN)" --timestamp $(PACKAGE)
endif
else
	rm -rf $(DIST)/$(NAME)
	mkdir -p $(DIST)/$(NAME)/bin $(DIST)/$(NAME)/share/applications $(DIST)/$(NAME)/share/eigenkreide/eigenkleid-root
	cp packaging/eigenkleid-root.txt $(DIST)/$(NAME)/share/eigenkreide/eigenkleid-root/README.txt
	mkdir -p $(DIST)/$(NAME)/$(ICONS)/scalable/apps
	cp packaging/icon.svg $(DIST)/$(NAME)/$(ICONS)/scalable/apps/eigenkreide.svg
	cp $(PROGRAM) $(DIST)/$(NAME)/bin/
	cp packaging/eigenkreide.desktop $(DIST)/$(NAME)/share/applications/
	cp README.md $(DIST)/$(NAME)/
	mkdir -p $(DIST)/$(NAME)/$(MAN)
	@{ cat packaging/eigenkreide.1; $(PROGRAM) --help | sed -e 's/-/\\-/g' -e 's/^/\\\&/'; } | gzip -9n > $(DIST)/$(NAME)/$(MAN)/eigenkreide.1.gz
	mkdir -p $(DIST)/$(NAME)/share/doc/eigenkreide
	$(PROGRAM) --notices > $(DIST)/$(NAME)/share/doc/eigenkreide/$(NOTICES)
	tar -C $(DIST) -czf $(PACKAGE) $(NAME)
	@MAINTAINER="$(MAINTAINER)" \
	  python3 packaging/linux.py $(DIST)/$(NAME) $(VERSION) $(MACHINE) $(DIST)
endif
	@echo "The package is $(PACKAGE)"

notarize: ## Make a macOS package that opens on other Macs; needs SIGN and NOTARY_PROFILE
	@test "$(SYSTEM)" = Darwin || { echo "Only for macOS"; exit 1; }
	@test "$(SIGN)" != - && test -n "$(NOTARY_PROFILE)" || { echo "Set SIGN and NOTARY_PROFILE; README.md tells how."; exit 1; }
	@test -z "$(EIGENKLEID_DIR)" || { echo "A notarized package needs the pinned EigenKleid, without EIGENKLEID_DIR."; exit 1; }
	@changes=$$(git status --porcelain --ignore-submodules=none) || exit 1; test -z "$$changes" || \
	  { echo "Commit or remove these changes first:"; echo "$$changes"; exit 1; }
	@tags=$$(git ls-remote --tags origin "refs/tags/$(VERSION)" "refs/tags/$(VERSION)^{}") || exit 1; \
	  echo "$$tags" | grep -q "^$$(git rev-parse HEAD)" || \
	  { echo "This commit does not have the tag $(VERSION) at origin; README.md tells how to make a version."; exit 1; }
	$(MAKE) package
	packaging/notarize.sh "$(NOTARY_PROFILE)" $(PACKAGE)

install: build ## Copy the program to PREFIX
	mkdir -p "$(PREFIX)/bin"
	install -m 755 $(PROGRAM) "$(PREFIX)/bin/eigenkreide"
	mkdir -p "$(PREFIX)/share/eigenkreide/eigenkleid-root"
	install -m 644 packaging/eigenkleid-root.txt "$(PREFIX)/share/eigenkreide/eigenkleid-root/README.txt"
ifneq ($(SYSTEM),Darwin)
	mkdir -p "$(PREFIX)/share/applications"
	install -m 644 packaging/eigenkreide.desktop "$(PREFIX)/share/applications/"
	mkdir -p "$(PREFIX)/$(ICONS)/scalable/apps"
	install -m 644 packaging/icon.svg "$(PREFIX)/$(ICONS)/scalable/apps/eigenkreide.svg"
	mkdir -p "$(PREFIX)/$(MAN)"
	@{ cat packaging/eigenkreide.1; $(PROGRAM) --help | sed -e 's/-/\\-/g' -e 's/^/\\\&/'; } | gzip -9n > "$(PREFIX)/$(MAN)/eigenkreide.1.gz"
endif

icon: ## Make packaging/icon.png again after a change of icon.svg; only on macOS
	sips -s format png packaging/icon.svg --out packaging/icon.png

mcp: build ## Show the command that connects Claude Code to the program
	@echo 'claude mcp add eigenkreide -- "$(CURDIR)/$(PROGRAM)" mcp'

clean: ## Remove all build results; the next build takes some minutes
	cargo clean
