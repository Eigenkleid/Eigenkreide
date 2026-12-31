# Eigenkreide

A graphical user interface for [Eigenkleid](https://github.com/Eigenkleid/Eigenkleid), written in Rust with egui. The design is in
[docs/design.md](docs/design.md).

One build and one installation give two programs:

| Command | Program |
|---|---|
| `ekg`, or `eigenkreide` | the program with graphics |
| `ek`, or `eigenkleid` | the command-line program of Eigenkleid, for example `ek -e "disp(1+1)"` or `ek file.m` |

Both come from the same commit of Eigenkleid, and use the same settings and history in `~/.eigenkleid`.

## Install from source

There are no finished programs to download. Each way compiles both programs, which takes some minutes.

**With make.** The next section tells what a build needs. This installs into `~/.local`, or into the folder of `PREFIX`:

```bash
git clone --recurse-submodules https://github.com/Eigenkleid/Eigenkreide.git
```

```bash
make -C Eigenkreide install
```

The commands are in `~/.local/bin`, which must be in your `PATH`. `make install` does not replace a different program with the
name `ek` or `ekg`. On macOS, `make app` makes an application with its icon, `target/dist/Eigenkreide.app`, which you can move
to `/Applications`. The command `ek` is in the application, in `Contents/Resources/bin`.

The application has a signature of this computer only ("ad hoc"), so it needs no certificate. macOS sees each new build as a
different program, and asks again for permissions such as the microphone or the folder "Documents".

**As a package.** `make package` makes a `.deb`, an `.rpm` and a `.tar.gz` on Linux, for the distribution of the build
computer, and a `.dmg` on macOS. "Packages for other persons" has the details.

**With Homebrew.** The formula compiles both programs, on macOS and Linux. While the repositories are private, the first command
needs an SSH key with access to them:

```bash
brew tap eigenkleid/eigenkreide git@github.com:Eigenkleid/Eigenkreide.git
```

```bash
brew install --HEAD eigenkleid/eigenkreide/eigenkreide
```

This gives plain programs without an application for `/Applications`; `make app` makes one. The section "Version for Homebrew"
tells how to change the formula.

## Build

| Command | Function |
|---|---|
| `make help` | show all targets |
| `make run` | build and start |
| `make install` | install both programs and their short names |
| `make app` | an application for this Mac, without a certificate |
| `make upgrade` | move the pin to the newest Eigenkleid and build |
| `make check` | format check, clippy and tests |
| `make package` | a `.dmg` on macOS, or a `.tar.gz`, a `.deb` and an `.rpm` on Linux, in `target/dist` |

`eigenkreide --help` lists the options; with make, for example `make run ARGS="--empty ."`.

The build needs Rust 1.95 or later, CMake and a C++17 compiler. The first build compiles Eigenkleid and takes some minutes.
To read MAT-files of version 7.3, it also needs the static library of HDF5 (on macOS: `brew install hdf5`). The program
contains the library then, so other computers do not need it. Without it, the build gives a warning.

The first build downloads the crates and the sources of Eigen, PCRE2, miniaudio, stb, miniz and isocline. `make fetch`
downloads all of them, and then `make build OFFLINE=1` needs no network.

On Linux, the program loads these libraries when it starts: a Vulkan driver, `libxkbcommon`, `libwayland-client` for
Wayland, and `libxkbcommon-x11`, `libX11`, `libX11-xcb`, `libXcursor` and `libXi` for X11. File dialogs need the XDG desktop
portal of the desktop, or `zenity`. For example, on Fedora:

```bash
sudo dnf install mesa-vulkan-drivers libxkbcommon libxkbcommon-x11 libwayland-client libX11 libX11-xcb libXcursor libXi
```

`make linux` finds problems in the Rust code for Linux, also on macOS. It does not compile Eigenkleid and does not run
tests. It needs `rustup`, and one time `rustup target add x86_64-unknown-linux-gnu`.

The Eigenkleid sources are the git submodule `vendor/Eigenkleid`, at a pinned commit. `make upgrade` moves the pin to the
newest commit of its `main` branch; run `make check` before you commit the new pin. After a `git pull` that moved the pin,
`git submodule update` gets the pinned commit. To work on both programs at the same time, give a different folder:
`make run EIGENKLEID_DIR=../Eigenkleid`.

| Key | Function |
|---|---|
| Enter | run the command; a new line if a block is not complete |
| Shift+Enter | new line |
| Up, Down, Ctrl+P, Ctrl+N | earlier commands that start with the same text; lines in a text with more lines |
| Ctrl+R, Ctrl+S | search in the earlier commands while you type; again for the next match; Enter runs, Escape edits, Ctrl+G goes back |
| Tab | complete a variable, function, keyword, field, property, method or file; with more than one candidate, a list opens |
| Tab, Shift+Tab, Up, Down in the list | the next or the previous candidate; Enter, Right or a number takes it, Escape closes the list |
| Shift+Tab, Ctrl+J, Shift+Enter | a new line |
| Alt+M | go to the other parenthesis of a pair |
| Ctrl+C | stop the running command; again after one second, also stop its cleanup task |
| Ctrl+A, Ctrl+E | start and end of the line |
| Ctrl+B, Ctrl+F, Alt+B, Alt+F | one character or word back and forward |
| Ctrl+D, Ctrl+H | delete the next or the last character |
| Ctrl+K, Ctrl+U, Ctrl+W, Alt+D, Alt+Backspace | cut to the end or start of the line, back to the last space or the selection, the next or the last word |
| Ctrl+Y, Alt+Y | insert the text that was cut last; exchange it for an earlier one |
| Ctrl+T | exchange two characters |
| Ctrl+\_, Ctrl+/, Ctrl+Z | undo |
| Ctrl+L | empty the pane "Commands" |
| Ctrl+Tab, Ctrl+Shift+Tab | next or previous tab, also from the editor and from figures |

Alt is the Option key on macOS. Option with a different key makes its usual character.

The history is in `~/.eigenkleid/history` (or the file in `EIGENKLEID_HISTORY`), which the program `eigenkleid` uses too, also at
the same time.

While a command runs, the cursor of the prompt is blue and does not blink. Text that you type then stays in the prompt, and
Enter does nothing until the command ends. In a `pause` without a time, the usual cursor blinks, and the next key goes to
the program.

When a program asks with `input`, `menu` or `keyboard`, its question takes the place of the usual prompt, and Enter sends
the line to the program. The text that was in the prompt before comes back after the answer. Ctrl+D in an empty line ends
the input, and Stop ends the program. `clipboard` uses the clipboard of the system.

Long lines of the output continue in the next row; "Wrap Long Lines" in the menu View turns this off. A copy has no line
breaks at these places.

A drag over the output selects text, also from the free space beside or below the lines. A double-click selects a word, a
triple-click a line, and Shift+click makes the selection longer. Cmd+C (Ctrl+C on Linux) copies it. A click on an
underlined error opens the file at its line.

A double-click opens a variable from the workbench, or prepares an assignment for a cell of a table. A right-click on the tab of a figure moves it to a window of its own.

A right-click on the tab of a file shows its path. The menu can copy the path, open the folder of the file (in macOS, the
Finder selects it), show the file in the pane "Files", and close the file or the others. A right-click in the pane "Files" gives
the same menu for a file; for a folder it opens the folder itself. In macOS, Control+click is a
right-click.

## Files and editor

The pane "Files" shows the current folder with its full path, and follows `cd`. A click on a folder expands it in place, at any depth, and the
current folder stays the same. A double-click on a folder, or "Set as current folder" in its menu (right-click), changes the
current folder. A double-click opens a `.m` file in the editor, or loads a `.mat` file after a question. "Up" goes to the
parent folder. "path" marks files and folders on the search path.

| Key in the editor | Function |
|---|---|
| Ctrl+Enter (macOS: Cmd+Enter), F5 | save the file and run it, as a command in the pane "Commands" |
| Ctrl+S (Cmd+S) | save |
| Ctrl+Shift+S (Cmd+Shift+S) | save with a different name |

A dot before the name shows changes that are not saved. The program asks before it closes such a file. A click on an
underlined error opens its file at the line. A file runs from any folder: a script with its full path, and a function
without arguments after `addpath` of its folder. When a different program changes an open
file, the editor shows the new text, or a warning if the file also has changes in the editor. "Quit" in the menu of the Dock
gives no question; the next start then shows the changes again.

In a 3-D figure, a drag turns the view and the wheel zooms. In a 2-D figure, a drag moves the content, and the mouse wheel
zooms around the pointer: Shift is for x only, Alt for y only, and on the numbers of an axis only this axis zooms. On a
trackpad, two fingers move the content and a pinch zooms. A double-click restores the view. The program gets the new view: `get(gca, 'View')` and `xlim` give what the figure shows.

## Menus

On macOS the menus are in the menu bar of the system, and on Linux at the top of the window. "Keyboard Shortcuts" in the
menu Help lists all keys. "Find..." searches in the file of the editor, or in the output when you work in the command
window. The menu Window lists the windows of this workbench and all other open workbenches.

Each workbench is a process of its own. On macOS it thus has its own icon in the Dock, with its name, and its own menu bar.
Cmd+Tab shows each workbench, and Cmd+` changes only between the windows of one workbench. On Linux the prompt
keeps its Ctrl keys: Ctrl+A, F, G, N, S and W do not do the commands of the menus there, and the menus then do not show
them. The commands work from the menus; for example, "Select All" selects the text of the prompt.

## Settings

"Settings..." (Cmd+, or Ctrl+,) opens a window with the theme (light, dark, or the one of the system), the fonts and the
size of the text. Texts and the pane "Commands" have a font and a size each. Figures stay white with their own font, so that they look like their
files. The settings are in `~/.eigenkleid/eigenkreide/settings.json`.

Its page "Shared with eigenkleid" has the settings that the program `eigenkleid` also uses: prompts, history, number format,
search path, startup script, workers and the largest array. They are in `~/.eigenkleid/config`. The usual folder for your
functions is `~/eigenkleid/tools`, and the usual startup script is `~/eigenkleid/startup.m`. If the script keeps the program
from its start, `EIGENKLEID_CONFIG= eigenkreide` starts without the file.

## First start

The first start asks before it creates files: the settings file `~/.eigenkleid/config` and the folder of the default
workbench, `~/.eigenkleid/workbenches/default`. "No, quit" changes nothing. A different folder for the default workbench goes
into the settings file, as `workbench = <folder>`. If there are files of GNU Octave, the window also offers to copy the
history, to use the folders that `savepath` kept, and to run `~/.octaverc` at each start. The files of Octave do not
change. The program `eigenkleid` asks the same question on a terminal, and uses the same files.

## Sessions

The program starts in the working directory of the last session, with its variables. The first session starts in your home
folder; the application in macOS first asks for a folder, and "Cancel" gives the home folder. A folder in the command line goes before the last one.

| Command | Function |
|---|---|
| `exit`, `quit`, `exit(3)` | save the state and end the program, with an exit code |
| `clear` | an empty workspace, also for the next session |
| `eigenkreide --empty` | a session without the saved variables, which does not change the saved state |

The state is in the folder of the workbench, usually `~/.eigenkleid/workbenches/default`: variables in `workspace.mat`, the
working directory in `session`. `EIGENKLEID_PREFDIR` gives a different folder than `~/.eigenkleid`. The program saves two
seconds after a command (when the variables have at most 64 MB) and at its end. Dates, durations and categorical arrays come
back; some objects cannot be saved, and the next session shows their names. GPU arrays come back as usual
arrays. Figures are not saved.

## Workbenches

A workbench has its own variables, working directory, window, layout of the tabs and open files. The next start gives them
back. Each workbench runs in a process of its own; the command history is common.

| Action | Function |
|---|---|
| File, "New Workbench", `eigenkreide --new` | a temporary workbench: its variables are not kept |
| "Keep as..." in the bar | gives a temporary workbench a name, and keeps it from now on |
| File, "Open Workbench..." or "Open Recent Workbench", `eigenkreide --workbench name` | opens a workbench, or brings its window to the front. A new name in the command line makes a new workbench |
| "Quit All Workbenches" | closes all windows; each one asks about files that are not saved |

Without a name, the program opens the workbenches that were open at its last end, or the workbench `default`. Windows that
you close within 10 seconds count as open together. "Open the last workbenches at the start" in the settings turns this
off. A second start without a name, while `default` is open, gives a temporary workbench.

A right-click on the free part of the bar shows the folder of the workbench and the folders above it; a click on one opens
it. On macOS, a right-click on the title of the window does the same.

The folder of a workbench is `~/.eigenkleid/workbenches/<name>`; a name with a slash is the path of a folder. In the command
line, this path can be relative to the current folder; in the window it must be a full path. To remove a workbench, close
it and delete its folder. A MAT-file is not a workbench: use `load`. Figures do not come back.

## Files

| Command | Function |
|---|---|
| `exportgraphics(gcf, 'a.pdf')` | the content without the empty border; also for one axes |
| `print('-dpng', '-r300', 'a')`, `saveas(gcf, 'a.svg')` | the complete figure |

The formats are PNG, JPG, SVG and PDF. SVG and PDF contain lines and outlines of characters; 3-D axes, images and
contours are pictures in these files. A right-click on the tab of a figure prepares the command. Texts take the markup
`tex`, or LaTeX formulas with `'Interpreter', 'latex'`.

## Figures with controls

`uicontrol`, `uimenu`, `uifigure` with its components, `ginput`, `uiwait` and the dialogs work. A `uifigure` opens in a
window of its own. Tables, tabs, trees and scroll bars work too. While a program waits, Stop ends it; after `pause`, any
key continues it. Exported files do not contain the controls.

## Control through MCP

`eigenkreide mcp` is a server for the Model Context Protocol on standard input and output. It controls the running program
that started last, or the one with the workbench `eigenkreide mcp <name>`. For Claude Code:

```bash
claude mcp add eigenkreide -- "$PWD/target/release/eigenkreide" mcp
```

| Tool | Function |
|---|---|
| `evaluate`, `wait`, `interrupt` | run code, wait for its end, stop it |
| `answer` | give a line to a program that waits in `input`, `menu` or `keyboard` |
| `status`, `read_variable`, `read_output` | variables, figures, values, the pane "Commands" |
| `screenshot` | a picture of one figure or of the window |

The commands are visible in the pane "Commands" with the mark `% MCP`. The client can run any code with your
permissions. The connection is a socket in `~/.eigenkleid/eigenkreide`, which only your user can open; with `--no-mcp` it
takes no commands.

## Packages for other persons

`make package` on macOS gives a `.dmg` for the type of processor and the version of macOS of the build computer, or later
versions. Without `SIGN`, it has no signature of a developer, and macOS stops the first start. The receiver then opens
System Settings, "Privacy & Security", and selects "Open Anyway" for Eigenkreide. Do this only for a file from a person that
you know.

A package that opens without this step needs a signature and a check by Apple ("notarization"). Do these steps one time:

1. Become a member of the Apple Developer Program.
2. Make a certificate of the type "Developer ID Application": in Xcode, Settings, Accounts, "Manage Certificates", or on
   the developer website. A certificate "Apple Development" is only for your own devices.
3. Make an app-specific password for your Apple account at account.apple.com.
4. Keep it in the keychain with a name, here `eigenkreide`. The command asks for the password:

```bash
xcrun notarytool store-credentials eigenkreide --apple-id "<Apple account>" --team-id "<team>"
```

`security find-identity -p codesigning -v` shows the name of the certificate. Write both names into the file `local.mk`,
which git ignores, without quotation marks:

```make
SIGN = Developer ID Application: <name> (<team>)
NOTARY_PROFILE = eigenkreide
```

Then, for each package:

```bash
make notarize
```

The commit needs a tag with the version number, which is also at `origin`. For a new version, change `version` in
`Cargo.toml`, run `make check`, which also changes `Cargo.lock`, and commit both files. Then, for example for 0.3.0:

```bash
git tag -a 0.3.0 -m "Eigenkreide 0.3.0"
```

```bash
git push origin main 0.3.0
```

`make notarize` stops without this tag. It also stops when the folder has changes without a commit, also in
`vendor/Eigenkleid`, or files that git does not know. It builds and signs the package, sends it to Apple, waits for the
answer, attaches it to the `.dmg` and does the check of macOS. `make package` only signs, and `make package SIGN=-` does
not use the certificate.

The program has the hardened runtime with two exceptions, in `packaging/entitlements.plist`: it can load MEX files
without a signature of the same developer, and it can use the microphone.

On Linux, `make package` makes the `.deb` and the `.rpm` with two cargo subcommands, on each distribution. It does not
install them. Without one of them, it tells the command and makes the other packages:

```bash
cargo install --locked cargo-deb cargo-generate-rpm
```

The programs go to `/usr/bin`, with the short names `ek` and `ekg`, and the other files to `/usr/share` and
`/usr/lib/eigenkleid`. In the `.rpm`, the short names are small scripts, because its tool cannot make links. The packages need the libraries that the program links
or opens, in the versions of the build computer or later. For a package that installs on an older distribution, build it
on that distribution. `MAINTAINER`, also in `local.mk`, sets this field of the `.deb`.

`lintian` and `rpmlint` still report some points: the packages have no changelog and no web address. The message
"embedded-library zlib" probably comes from parts that read the same format, such as miniz; the program uses the shared zlib.

In `eigenkreide`, `matlabroot` gives the folder `eigenkleid-root`, which the build makes in `target/release` and a package contains. Its
folder `toolbox`, with a file for each function of the library, exists only in the interpreter. These files have no text,
so a click on the place of an error in such a function shows a note.

The window of the disk image has its picture from `packaging/background.svg`; `packaging/window.py` has its size and the
places of the icons.

The icon of the program, the packages and the disk image comes from `packaging/icon.svg`. After a change of it, `make icon`
on macOS makes `packaging/icon.png`, which the build uses.

The `mex` command of a package needs a compiler, and the folder with the MEX headers in `EIGENKLEID_MEX_INCLUDE`: the
package does not have them.

## Version for Homebrew

The formula is [Formula/eigenkreide.rb](Formula/eigenkreide.rb), and Homebrew reads it from this repository. It permits no
downloads during a build, so the formula names each source with its checksum. `make upgrade` writes these sources again, and
`make check` compares them with those of Eigenkleid.

A version needs public repositories with a tag in each of them. The tag of Eigenkleid must be on the commit that Eigenkreide
uses. Then, with the tag of Eigenkreide checked out:

```bash
python3 packaging/homebrew/release.py <tag> <tag of Eigenkleid>
```

This writes the addresses and checksums into the formula, changes the address for SSH to the public one, does the checks of
Homebrew, installs the version and tests it. It also tells which points of the audit are left, and why. Then commit the formula
on `main`. `brew install` then needs no `--HEAD`.

## Upgrade from EigenRab2

Eigenkreide was called EigenRab2 before version 0.2.0, and Eigenkleid was called EigenLab2.

- **Settings, history and workbenches:** close all windows of EigenRab2. The first start of `eigenkreide` or `eigenkleid`
  asks, and then moves `~/.eigenlab` to `~/.eigenkleid`. Do not start the old program after that: it makes a new
  `~/.eigenlab`. If both folders exist, only `~/.eigenkleid` is used. Your own folder `~/eigenlab` is still used, beside
  `~/eigenkleid`.
- **macOS:** the app has a new identifier, so macOS asks again for the microphone and for folders. Delete `EigenRab2.app`.
  An application from the last days of December 2026 can have the name `EigenKreide.app`, with a large K. Delete it before
  you copy the new one: most disks see both names as one file. The identifier is the same, so the settings stay.
- **Linux:** install the new package by its file; it replaces the package `eigenrab`. After `make install`, delete the
  files with the name `eigenrab` in `PREFIX`.
- **MCP:** register the program again with the command in this file, and remove the entry `eigenrab`.
- **Variables of the environment** with `EIGENLAB_` now start with `EIGENKLEID_`. The start warns about old ones in the
  terminal.
- **Programs:** error identifiers start with `Eigenkleid:` and not with `EigenLab:`.

## License

Copyright (C) 2026 Michael Tesch. The source code of Eigenkreide has the [Mozilla Public License 2.0](LICENSE), as Eigenkleid
and Eigen have. The parts from other authors in the program keep their own licenses.

## Parts from other authors

"About Eigenkreide" shows the versions, the licenses and the notices of all parts from other authors, and `eigenkreide --notices`
writes them. A package has them in `THIRD-PARTY-NOTICES.txt`: on macOS in the folder
`Contents/Resources` of the app, and on Linux in `share/doc/eigenkreide`. The build makes the list from `Cargo.lock` and from the
pinned Eigenkleid. It stops, and a test fails, when a crate has a license that is not in the list of permissive licenses in
`crates/eigenkreide/src/notices.rs`.
