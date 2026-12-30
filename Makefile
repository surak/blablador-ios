# Blablador — building, running and deploying on this machine.
#
#   make              the list of targets
#   make build        Debug build for the Mac
#   make run          build if anything changed, then open the Mac app
#   make sim          build, install and start on the iOS simulator
#   make phone        build, install and start on the connected iPhone/iPad
#   make deploy       = make phone (the same target, for the name one reaches for)
#   make release      Mac DMG, Mac zip and the Android APK into dist/ (an installer already
#                     there is left alone unless FORCE=1, so a released copy is never replaced)
#   make clean        throw the build products away
#
# A few things can be pointed elsewhere:
#   make sim SIM="iPhone 17 Pro"        (without SIM: the booted simulator, else the first iPhone)
#   make phone DEVICE=<UDID or name>    (without DEVICE: the connected iPhone/iPad; make devices lists them)
#   make build CONFIG=Release           any build/deploy target takes CONFIG
#   make install-phone CONFIG=Release   a release build onto the phone

SHELL := /bin/bash

PROJECT     := Blablador/Blablador.xcodeproj
SCHEME      := Blablador
APP         := Blablador.app
BUNDLE_ID   := de.fz-juelich.blablador
# The Apple developer team the phones are registered under.
TEAM        := 4Q84Z7RZ3Z
CONFIG      ?= Debug

# Empty: the booted simulator, else the first iPhone there is. A name or udid picks one.
SIM         ?=
# Empty: the iPhone/iPad devicectl reports as connected. A name or udid picks one.
DEVICE      ?=

VERSION     := $(shell sed -n 's/.*MARKETING_VERSION = \(.*\);/\1/p' $(PROJECT)/project.pbxproj | head -1)

# Where the products go, one folder per platform; DD_RELEASE is the one the release notes name.
# build/ is in .gitignore.
DD          := build
DD_MAC      := $(DD)/mac
DD_SIM      := $(DD)/sim
DD_DEVICE   := $(DD)/device
DD_RELEASE  := $(DD)/dd

MAC_APP     := $(DD_MAC)/Build/Products/$(CONFIG)/$(APP)
SIM_APP     := $(DD_SIM)/Build/Products/$(CONFIG)-iphonesimulator/$(APP)
DEVICE_APP  := $(DD_DEVICE)/Build/Products/$(CONFIG)-iphoneos/$(APP)
MAC_REL_APP := $(DD_MAC)/Build/Products/Release/$(APP)
REL_APP     := $(DD_RELEASE)/Build/Products/Release/$(APP)

XCODEBUILD  := xcodebuild -project $(PROJECT) -scheme $(SCHEME)
comma       := ,

.PHONY: help version check project xcode ls \
        build build-mac mac build-sim build-device \
        run run-mac sim install-sim uninstall-sim log-sim deploy \
        phone install-phone uninstall-phone devices \
        lint test test-app test-android test-cli test-desktop test-all \
        apk android release release-mac release-app apk-release apk-sign apk-cert-check dmg zip \
        clean clean-mac clean-sim clean-device clean-xcode distclean

.DEFAULT_GOAL := help

# ---------------------------------------------------------------- help

help:
	@echo "Blablador $(VERSION)"
	@echo
	@echo "  Build"
	@echo "    make build            Debug build for the Mac"
	@echo "    make mac              Release build for the Mac, both architectures"
	@echo "    make build-sim        Debug build for the iOS simulator"
	@echo "    make build-device     Debug build for an iPhone/iPad, signed"
	@echo "    make project          regenerate the Xcode project from Blablador/project.yml (xcodegen)"
	@echo "    make xcode            open the project in Xcode"
	@echo "    make check            say what is missing on this machine"
	@echo
	@echo "  Run and deploy"
	@echo "    make run              open the Mac app, building first if anything changed"
	@echo "    make sim              the same on the simulator (SIM=\"iPhone 17 Pro\" picks another)"
	@echo "    make phone            and on the connected iPhone/iPad — deploy is the same target"
	@echo "                          (DEVICE=<UDID or name> picks another, make devices lists them)"
	@echo "    make install-sim      install and start what is built, no build"
	@echo "    make install-phone    the same on the phone (CONFIG=Release for a release build)"
	@echo "    make uninstall-sim    take it off the simulator (uninstall-phone: off the phone)"
	@echo "    make devices          list simulators, phones and adb devices"
	@echo "    make log-sim          stream the app's log from the simulator"
	@echo "    make ls               where the built apps are"
	@echo
	@echo "  Tests"
	@echo "    make lint             check tracked edits, doc links and command tables"
	@echo "    make test             swift test — the app's sources as BlabladorCore"
	@echo "    make test-all         and the Android, cli and desktop tests"
	@echo "    make test-android     cd android && ./gradlew :app:testDebugUnitTest"
	@echo "    make test-cli         cd cli && cargo test"
	@echo "    make test-desktop     cd desktop && cargo test"
	@echo
	@echo "  Other platforms and installers"
	@echo "    make apk              Android debug APK"
	@echo "    make release          DMG, Mac zip and release APK as Blablador-$(VERSION)-… in dist/"
	@echo "    make dmg              only the DMG (zip: only the zip)"
	@echo
	@echo "  Documentation"
	@echo "    make docs             generate build/site (see docs/development/publishing.md)"
	@echo "    make docs-serve       build and preview at http://127.0.0.1:8000"
	@echo
	@echo "  Cleaning"
	@echo "    make clean            the build products of every platform here"
	@echo "    make clean-xcode      xcodebuild clean as well"
	@echo "    make distclean        also .build, cargo targets and the Android build folders (dist/ stays)"

.PHONY: docs docs-serve
docs:
	python3 scripts/site/build.py

docs-serve: docs
	python3 -m http.server 8000 --bind 127.0.0.1 --directory build/site

version:
	@echo $(VERSION)

check:
	@printf '%-12s' xcodebuild; xcodebuild -version 2>/dev/null | head -1 || echo "missing (install Xcode)"
	@printf '%-12s' xcodegen; command -v xcodegen >/dev/null && xcodegen --version || echo "missing (brew install xcodegen)"
	@printf '%-12s' swift; swift --version 2>/dev/null | head -1
	@printf '%-12s' cargo; command -v cargo >/dev/null && cargo --version || echo "missing (~/.cargo/bin/cargo, ~/.rustup/toolchains/*/bin)"
	@printf '%-12s' java; command -v java >/dev/null && java -version 2>&1 | head -1 || echo "missing (the Android build needs it)"
	@printf '%-12s' adb; command -v adb >/dev/null && adb version | head -1 || echo "missing (optional, Android platform-tools)"
	@printf '%-12s' dmgbuild; command -v dmgbuild >/dev/null && echo present || echo "not installed (make-dmg.sh makes a venv)"
	@echo "Xcode at $$(xcode-select -p)"

# ---------------------------------------------------------------- the project

project:
	cd Blablador && xcodegen generate

xcode:
	open $(PROJECT)

ls:
	@echo "Mac        $(MAC_APP)"
	@echo "simulator  $(SIM_APP)"
	@echo "device     $(DEVICE_APP)"
	@echo "release    $(REL_APP)"
	@ls -d $(MAC_APP) $(SIM_APP) $(DEVICE_APP) $(REL_APP) 2>/dev/null || true

# ---------------------------------------------------------------- build

build: build-mac

build-mac:
	$(XCODEBUILD) -configuration $(CONFIG) -sdk macosx \
		-destination 'generic/platform=macOS' -derivedDataPath $(DD_MAC) build

# A Release build for both Mac architectures; the app embeds a universal bla (scripts/embed-cli.sh).
mac:
	$(XCODEBUILD) -configuration Release -sdk macosx \
		-destination 'generic/platform=macOS' ARCHS="arm64 x86_64" ONLY_ACTIVE_ARCH=NO \
		-derivedDataPath $(DD_MAC) build
	@file $(MAC_REL_APP)/Contents/Resources/bla || true

build-sim:
	$(XCODEBUILD) -configuration $(CONFIG) -sdk iphonesimulator \
		-destination '$(call sim_dest)' -derivedDataPath $(DD_SIM) build

# Signing needs the team; Xcode has to have that team's account signed in.
build-device:
	$(XCODEBUILD) -configuration $(CONFIG) -sdk iphoneos \
		-destination 'generic/platform=iOS' -derivedDataPath $(DD_DEVICE) \
		DEVELOPMENT_TEAM=$(TEAM) -allowProvisioningUpdates build

# ---------------------------------------------------------------- run and deploy

# "yes" when there is no built app, or a source, resource or project file is newer than it: $1 = the products folder.
needs_build = $(shell test -d "$1/$(APP)" && test -z "$$(find Blablador/Blablador Blablador/BlabladorShare \
	Blablador/Blablador.xcodeproj -type f -newer "$1/$(APP)" -print -quit)" || echo yes)

run: run-mac

run-mac:
	@if [ -n "$(call needs_build,$(DD_MAC)/Build/Products/$(CONFIG))" ]; then \
		$(MAKE) --no-print-directory build-mac; \
	else echo "the build is current: opening it"; fi
	@open $(MAC_APP)

# The simulator to act on, as a udid: the one SIM names (a name or a udid), else the booted one, else the first
# iPhone. Empty when the machine has none of those; build-sim then builds for any simulator at all.
sim_udid = $(shell d="$$(xcrun simctl list devices available)"; \
	if [ -n "$(SIM)" ]; then \
		printf '%s\n' "$$d" | grep -F -- "$(SIM)" | sed -n 's/.*(\([0-9A-F-]*\)).*/\1/p' | head -1; \
	else \
		id=$$(printf '%s\n' "$$d" | grep Booted | sed -n 's/.*(\([0-9A-F-]*\)).*/\1/p' | head -1); \
		[ -n "$$id" ] || id=$$(printf '%s\n' "$$d" | grep -E '^ *iPhone' | sed -n 's/.*(\([0-9A-F-]*\)).*/\1/p' | head -1); \
		printf '%s\n' "$$id"; \
	fi)

sim_dest = $(if $(call sim_udid),platform=iOS Simulator$(comma)id=$(call sim_udid),generic/platform=iOS Simulator)

sim:
	@if [ -n "$(call needs_build,$(DD_SIM)/Build/Products/$(CONFIG)-iphonesimulator)" ]; then \
		$(MAKE) --no-print-directory build-sim; \
	else echo "the build is current: installing it"; fi
	@$(MAKE) --no-print-directory install-sim

install-sim:
	@# The Simulator window opens where this Xcode has one; a headless boot works too.
	@udid='$(call sim_udid)'; \
	if [ -z "$$udid" ]; then echo "No simulator matches '$(SIM)'; make devices lists them." >&2; exit 1; fi; \
	xcrun simctl boot "$$udid" 2>/dev/null || true; \
	open -a Simulator >/dev/null 2>&1 || true; \
	xcrun simctl bootstatus "$$udid" -b >/dev/null; \
	xcrun simctl install "$$udid" '$(SIM_APP)' || exit 1; \
	xcrun simctl terminate "$$udid" $(BUNDLE_ID) 2>/dev/null || true; \
	xcrun simctl launch "$$udid" $(BUNDLE_ID) && echo "running on $$udid"

uninstall-sim:
	@udid='$(call sim_udid)'; \
	if [ -z "$$udid" ]; then echo "No simulator matches '$(SIM)'." >&2; exit 1; fi; \
	xcrun simctl uninstall "$$udid" $(BUNDLE_ID) && echo "removed from $$udid"

log-sim:
	@udid='$(call sim_udid)'; \
	if [ -z "$$udid" ]; then echo "No simulator matches '$(SIM)'." >&2; exit 1; fi; \
	xcrun simctl spawn "$$udid" log stream --level debug --predicate 'process == "Blablador"'

# $(DEVICE) if it was given, else the connected iPhone/iPad — never a simulator.
phone_udid = $(shell if [ -n "$(DEVICE)" ]; then echo "$(DEVICE)"; else \
	xcrun devicectl list devices 2>/dev/null | grep physical | grep -v unavailable | \
		sed -n 's/^.*[[:space:]]\([0-9A-F-]\{20,\}\) (UDID).*/\1/p' | head -1; fi)

deploy: phone

phone:
	@if [ -n "$(call needs_build,$(DD_DEVICE)/Build/Products/$(CONFIG)-iphoneos)" ]; then \
		$(MAKE) --no-print-directory build-device; \
	else echo "the build is current: installing it"; fi
	@$(MAKE) --no-print-directory install-phone

install-phone:
	@udid='$(call phone_udid)'; \
	if [ -z "$$udid" ]; then \
		echo "No iPhone/iPad found at the moment:" >&2; \
		echo "  plug it in, unlock it and trust this Mac — Xcode's Devices window has to have seen it once," >&2; \
		echo "  or name it: make phone DEVICE=<UDID or name>  (see make devices)." >&2; \
		xcrun devicectl list devices 2>/dev/null | grep physical | sed 's/^/  /' >&2; \
		exit 1; \
	fi; \
	echo "installing $(DEVICE_APP) on $$udid"; \
	xcrun devicectl device install app --device "$$udid" '$(DEVICE_APP)' || exit 1; \
	xcrun devicectl device process launch --device "$$udid" --terminate-existing $(BUNDLE_ID) \
		&& echo "started on $$udid"

uninstall-phone:
	@udid='$(call phone_udid)'; \
	if [ -z "$$udid" ]; then echo "No iPhone/iPad found; make devices shows what there is." >&2; exit 1; fi; \
	xcrun devicectl device uninstall app --device "$$udid" $(BUNDLE_ID) && echo "removed from $$udid"

devices:
	@echo "Simulators (make sim SIM=…):"
	@xcrun simctl list devices available | sed 's/^/  /'
	@echo
	@echo "Xcode's devices (make phone DEVICE=…), the physical ones:"
	@xcrun devicectl list devices 2>/dev/null | grep -E 'Name|physical|----' | sed 's/^/  /'
	@echo
	@echo "Android (adb):"
	@if command -v adb >/dev/null; then adb devices | sed 's/^/  /'; else echo "  adb not installed"; fi

# ---------------------------------------------------------------- tests

# CI compares the merge checkout with its first parent. Local checks include staged and unstaged edits.
LINT_BASE ?= HEAD
lint:
	git diff --check "$(LINT_BASE)" --
	git -c core.whitespace=tab-in-indent diff --check "$(LINT_BASE)" -- '*.swift' '*.kt' '*.kts' '*.rs' '*.py' '*.yml' '*.yaml'
	python3 scripts/check-docs.py
	python3 scripts/check-supply-chain.py

test: test-app

test-app:
	swift test

test-android:
	cd android && ./gradlew :app:testDebugUnitTest

test-cli:
	cd cli && cargo test

test-desktop:
	cd desktop && cargo test

test-all: test-app test-android test-cli test-desktop

# ---------------------------------------------------------------- Android

android: apk

apk:
	cd android && ./gradlew :app:assembleDebug
	@echo "APK: android/app/build/outputs/apk/debug/app-debug.apk"

# ---------------------------------------------------------------- installers into dist/

release: release-mac apk-release

release-app:
	$(XCODEBUILD) -configuration Release -sdk macosx \
		-destination 'generic/platform=macOS' ARCHS="arm64 x86_64" ONLY_ACTIVE_ARCH=NO \
		-derivedDataPath $(DD_RELEASE) build
	@file $(REL_APP)/Contents/Resources/bla || true
	@# An app whose seal is broken cannot update itself: its updater refuses the download. Never ship one.
	codesign --verify --strict --deep $(REL_APP)

release-mac: release-app dmg zip

# An installer already in dist/ is never overwritten: it may be the copy that was released.
# FORCE=1 replaces it. The check comes first, so a refused make has not spent the build either —
# these are phony, so make would otherwise run `release-app` before it looks.
guard = @if [ -e "$1" ] && [ -z "$(FORCE)" ]; then \
	echo "$1 is already in dist/ — it may be the released copy; FORCE=1 replaces it." >&2; exit 1; fi

# The installer DMG: scripts/make-dmg.sh draws the background and lays the window out.
dmg:
	$(call guard,dist/Blablador-$(VERSION)-macOS.dmg)
	$(MAKE) --no-print-directory release-app
	mkdir -p dist
	scripts/make-dmg.sh $(REL_APP) dist/Blablador-$(VERSION)-macOS.dmg
	@cd dist && shasum -a 256 Blablador-$(VERSION)-macOS.dmg

# The zip AppUpdater downloads: its name and checksum have to match the release exactly.
zip:
	$(call guard,dist/Blablador-$(VERSION)-macOS.zip)
	$(MAKE) --no-print-directory release-app
	mkdir -p dist
	ditto -c -k --sequesterRsrc --keepParent $(REL_APP) dist/Blablador-$(VERSION)-macOS.zip
	@cd dist && shasum -a 256 Blablador-$(VERSION)-macOS.zip

apk-release:
	$(call guard,dist/Blablador-$(VERSION)-android.apk)
	mkdir -p dist
	cd android && ./gradlew :app:assembleRelease
	@$(MAKE) --no-print-directory apk-sign IN=android/app/build/outputs/apk/release/app-release-unsigned.apk OUT=dist/Blablador-$(VERSION)-android.apk
	@$(MAKE) --no-print-directory apk-cert-check APK=dist/Blablador-$(VERSION)-android.apk
	@cd dist && shasum -a 256 Blablador-$(VERSION)-android.apk

# Signs with the release key (Android 9 and later, through the rotation in android/signing/lineage) and with the
# old debug key the first releases used (Android 8, and the proof for the rotation). The release key's password is
# in the login Keychain as blablador-android-release. Neither key goes to CI.
ANDROID_RELEASE_KS ?= $(HOME)/.config/blablador/android-release.jks
ANDROID_OLD_KS     ?= $(HOME)/.android/debug.keystore
apk-sign:
	@test -n "$(APKSIGNER)" || { echo "apksigner not found; set APKSIGNER or ANDROID_HOME" >&2; exit 1; }
	@test -f "$(ANDROID_RELEASE_KS)" || { echo "No release key at $(ANDROID_RELEASE_KS)" >&2; exit 1; }
	@test -f "$(ANDROID_OLD_KS)" || { echo "No old signing key at $(ANDROID_OLD_KS)" >&2; exit 1; }
	"$(dir $(APKSIGNER))zipalign" -p -f 4 "$(IN)" "$(OUT).aligned"
	@BLA_KS_PASS=$$(security find-generic-password -a "$$USER" -s blablador-android-release -w) && export BLA_KS_PASS && \
	"$(APKSIGNER)" sign --in "$(OUT).aligned" --out "$(OUT)" --lineage android/signing/lineage --rotation-min-sdk-version 28 \
		--ks "$(ANDROID_OLD_KS)" --ks-pass pass:android --ks-key-alias androiddebugkey \
		--next-signer --ks "$(ANDROID_RELEASE_KS)" --ks-pass env:BLA_KS_PASS --ks-key-alias release
	@rm -f "$(OUT).aligned" "$(OUT).idsig"

# The signing certificate published in android/README.md must be the one the APK is signed with.
APKSIGNER ?= $(lastword $(sort $(wildcard $(or $(ANDROID_HOME),$(HOME)/Library/Android/sdk)/build-tools/*/apksigner)))
apk-cert-check:
	@test -n "$(APKSIGNER)" || { echo "apksigner not found; set APKSIGNER or ANDROID_HOME" >&2; exit 1; }
	@actual=$$("$(APKSIGNER)" verify --print-certs "$(APK)" | sed -n 's/.*certificate SHA-256 digest: //p' | head -1 | tr a-f A-F | sed 's/../&:/g; s/:$$//'); \
	documented=$$(grep -A3 'signing-certificate:' android/README.md | grep -Eo '([0-9A-F]{2}:){31}[0-9A-F]{2}'); \
	if [ -z "$$actual" ] || [ "$$actual" != "$$documented" ]; then \
		echo "Signing certificate $$actual does not match android/README.md ($$documented)" >&2; exit 1; fi; \
	echo "Signing certificate matches android/README.md"

# ---------------------------------------------------------------- cleaning

clean: clean-mac clean-sim clean-device
	@echo "cleaned the build products under $(DD)/"

clean-mac:
	rm -rf $(DD_MAC)

clean-sim:
	rm -rf $(DD_SIM)

clean-device:
	rm -rf $(DD_DEVICE)

clean-xcode:
	$(XCODEBUILD) -configuration Debug clean
	$(XCODEBUILD) -configuration Release clean

# Everything a checkout has to regrow — the installers in dist/ stay.
distclean: clean clean-xcode
	rm -rf .build $(DD_RELEASE) build-dev build-device build-mac
	rm -rf cli/target desktop/target
	rm -rf android/app/build android/build android/.gradle
	rm -rf $$HOME/Library/Developer/Xcode/DerivedData/Blablador-*
	@echo "dist/ kept; rm -rf dist to throw the installers away too"
