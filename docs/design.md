# Eigenkreide: design of a Rust user interface for Eigenkleid

Date: 2026-12-25. Decisions by the operator are marked **decided**. Milestones 1 to 4 have a first version; section 7
lists what is missing.

## 1. Summary

| Question | Decision |
|---|---|
| UI framework | egui with eframe and wgpu (**decided**) |
| Connection to Eigenkleid | the C++ library in the same process, behind a small C API and one Rust trait (**decided**) |
| Figures | docked tabs, which can become separate windows (**decided**) |
| Sequence | prompt and workspace, then figures, then the editor (proposed; accepted as the plan) |
| License | MPL 2.0, as Eigenkleid and Eigen have (**decided**) |

## 2. egui or GPUI

### 2.1 Comparison

State of 2026-12-25. "Test" refers to section 2.2.

| Topic | egui 0.38.1 | GPUI 0.3.0 | Better |
|---|---|---|---|
| Release cadence | [breaking release each 1 to 3 months][egui-rel] | [0.2.2 in 2025-10, 0.3.0 on 2026-12-09][gpui-crate]; [own repository][gpui], published from Zed | egui |
| API stability | before 1.0; changes are documented | before 1.0; [55 breaking changes wait for the next release][gpui-breaking] | egui |
| License | MIT or Apache-2.0 | Apache-2.0 | equal; both agree with MPL 2.0 |
| macOS, Linux, Windows | yes, through winit | yes, own backends for [X11 and Wayland][gpui-linux] | equal |
| Linux defects | [freeze when a second window is covered (Wayland)][egui-5145], [file drop on Wayland][egui-1563] | [slow on GNOME 50 with Wayland][gpui-103], [dead keys][gpui-125] | equal |
| Code editor | `TextEdit` with a color function; no folding, no line numbers | [GPUI Kit][kit]: syntax colors, folding, search, completion | GPUI |
| Right-to-left text | [not complete][egui-1016] | [not complete][gpui-36] | equal |
| Large tables | `egui_extras`, [`egui_table`][egui-crates]: visible rows only | GPUI Kit `DataTable`: visible rows only | equal |
| Custom GPU drawing | wgpu callback in the same render pass, on all systems | [none][gpui-14]; an image copy through main memory, or a native view on macOS only | egui |
| Mode | immediate: the window is described again for each frame | retained state, views are drawn again after `notify` | see 2.3 |
| Threads | UI on the main thread; `Context::request_repaint` from any thread | UI on the main thread; async tasks and a background executor | equal |
| Accessibility | AccessKit, [main window only][egui-9342]; [slow for long texts][egui-9054] | [AccessKit on all three systems][gpui-a11y] | GPUI |
| Docking | [`egui_dock`][egui-dock], [`egui_tiles`][egui-crates] | in GPUI Kit | equal |
| Several windows | yes, with open defects | yes, the normal case in Zed | GPUI |
| Plot crates | [`egui_plot`][egui-plot], current, but it looks for a maintainer | basic charts in GPUI Kit | egui |
| Similar programs | [Rerun][rerun]: 3-D views, plots and tables | Zed, Longbridge | egui |
| Main risk | the editor must be written for this program | new as a separate project; [feature requests wait][gpui-466]; GPUI Kit pins one exact version | egui |

### 2.2 Tests

Two programs, not kept in this repository. Release builds, Apple M4 Pro, macOS 27.3, 60 Hz display, window of 1200 x 800
points. "CPU" is the processor time of the whole process for each frame. Linux was **not** tested.

| Test | egui | GPUI |
|---|---|---|
| Line from 10^6 samples, reduced to 2200 points, moving | 60 fps, 1.3 ms CPU | 60 fps, 2.2 ms CPU |
| Surface of 980 000 triangles, rotating | 60 fps, 1.0 ms CPU | 60 fps, 3.7 ms CPU (image copy) |
| Table of 10^6 rows, 12 columns, scrolling | 60 fps, 2.0 ms CPU | 60 fps, 2.2 ms CPU |
| Editor, one insertion for each frame, 2000 lines | 60 fps, 2.0 ms CPU | 60 fps, 3.5 ms CPU |
| The same, 20 000 lines | 60 fps, 12 ms CPU, 680 MB | 60 fps, 19 ms CPU, 110 MB |
| The same, 200 000 lines | **10 fps**, 105 ms CPU, 3 GB | 60 fps, 20 ms CPU, 160 MB |
| Minimal program: first build, size | 33 s, 11.6 MB | 33 s, 8.4 MB |
| Test program with components: size | 12 MB | 28 MB |

- The CPU time of GPUI in the editor test includes syntax analysis on other threads, so the CPU numbers of the editor
  tests are not directly comparable.
- One of the three runs of GPUI with 20 000 lines had 47 fps; the other two had 60 fps.
- GPUI needs the Metal component of Xcode, or its option `runtime_shaders`.

### 2.3 Reasons for egui

1. **Figures cannot be replaced by a different program; the editor can.** egui draws 2-D and 3-D content with the same
   wgpu code on macOS and Linux. GPUI has no such interface on Linux.
2. Immediate mode agrees with data that changes during a computation: each frame shows the newest snapshot, and no
   second copy of the state must be kept equal. The cost is that long texts must be cut to their visible part.
3. The editor limit is far away: usual code files have less than 20 000 lines.

### 2.4 What would change it

- The editor becomes the most important part.
- GPUI gets [external GPU content][gpui-14] on Linux, and its releases become stable.
- egui fails on the Linux computer of the operator.

Slint (GPL option, stable 1.x) is the first alternative to examine then. iced, Xilem, Floem, Makepad, Freya, Tauri and
Dioxus were compared by release data only.

## 3. Connection to Eigenkleid

| | Library in the process (**decided**) | Separate process |
|---|---|---|
| Large data | shared without a copy: arrays are reference-counted and copy on write | protocol and shared memory |
| Crash (MEX, Eigenkleid) | ends the program | ends the workspace only |
| Stop of one long built-in function | not possible without checks in Eigenkleid | possible by force |
| Pool workers | threads in the process | threads in the other process |
| Build | CMake from `build.rs` | two programs |

Measured: at this time SIGINT ends `eigenkleid`, and `A = rand(3000); A*A` or `svd(rand(800))` takes seconds without a
point at which it can stop.

Rules that follow:

- **One Rust trait**, `Engine`, is the only way to the interpreter. A helper process, or a version of Eigenkleid in Rust,
  can replace the implementation later.
- **No C++ types outside `eigenkleid-sys`.** The C API has opaque handles; no C++ exception crosses it.
- The declarations of the C API are written by hand. It has approximately 30 functions, and `bindgen` would add
  libclang to the build.
- The program saves open files automatically before each evaluation when it has an editor.

### 3.1 Threads

```
UI thread (egui)                         interpreter thread (64 MB stack)
  Engine::eval(text)      ---channel-->    eval, then snapshot
  Engine::adjust(change)  ---channel-->    new view or limits, then snapshot
  Engine::interrupt()     ---flag------>   read at loop steps and at output
  Event::{Output, Workspace, Figures, Export, Done, Exit}  <--channel---   + Context::request_repaint
```

The UI thread never waits for the interpreter. It holds snapshots: a variable or a plot in the UI stays valid when the
interpreter changes or clears the original.

### 3.2 Data

| Data | Method |
|---|---|
| Output, errors | event for each piece of text |
| Workspace | after each evaluation: name, class, size, short preview |
| Variable table | a value handle; the UI reads only the visible cells |
| Edits in a table | an assignment such as `A(3,4) = 7`, evaluated as a command |
| Figures | after each evaluation, `drawnow` and `pause`: a snapshot of the object tree; point data is converted only when it changed |
| Zoom, rotation | `Engine::adjust` sets `XLim`, `YLim` and `View` after the end of the mouse movement; during a computation at the next `drawnow` or `pause` |
| Export | an event with the figure; the interpreter waits until the file exists |
| Clicks | callbacks (later) |

### 3.3 State of a session

| Item | Decision |
|---|---|
| Place | The folder of the workbench: `workspace.mat`, `session` (working directory, names of variables that were not saved), `lock` (with the process number), `window.json`, `unsaved.json` |
| Format | MAT-file version 5, written by the functions of Eigenkleid |
| Time | on the interpreter thread, two seconds after a command if no other command comes and the variables have at most 64 MB; always at the end of the program |
| Replacement | a complete new file is renamed over the old one |
| First start | the home folder and no variables |
| Objects | saved with their class; if the next session does not find the class in its folder, the values are in a structure, with a warning |
| Values that Eigenkleid cannot write | function handles and some objects, for example of `onCleanup`: the complete variable is left out, and the next session shows its name |
| GPU arrays | saved as usual arrays |
| Global variables | saved with their value; they are not global in the next session |
| File that cannot be read | renamed to `workspace-unreadable.mat`, so that no save replaces it |
| Empty start | `clear` for all later sessions, `--empty` for one session that keeps nothing |
| Second window | the first one has a file lock; others start without variables and do not save them |

After a crash, the state of the last idle time is there. When a long builtin function does not stop within two seconds
at the end, the same state remains.

`exit` and `quit` of Eigenkleid throw an `ExitRequest`, which `try` does not catch, and clear all variables at the end of
the evaluation, so that the `onCleanup` tasks run. The binding saves the base workspace before that. Then the window closes, and the process ends with the code.

## 4. What Eigenkleid must add

The first milestones work without changes in Eigenkleid. The C API is in this repository until it is stable.

| Addition | Reason | Interim solution here |
|---|---|---|
| `requestInterrupt()`: an atomic flag, read in `tick`, `execBlock` and the wait loops of the pool | Stop | not necessary: Eigenkleid has it |
| Interrupt checks in long functions (`svd`, `eig`, solvers) | Stop | none |
| `drawnow` and `input` | animation and dialogs | not necessary: `drawnow` and `pause` call the binding, and `input`, `menu` and `keyboard` read their lines through `setLineReader`; `clc` is replaced by the binding |
| Object numbers and change marks in `GraphicsObject` | cheap updates | the binding compares data pointers |
| Automatic `CLim`, the default color map `parula`, the contour matrix | figures and `get` must agree | the binding replaces `get`, `colormap` and the contour functions |
| Automatic limits and ticks, also for the colors | figures and `xlim` must agree | not necessary: Eigenkleid computes them (`axisLimits`, `axisTicks`), and the window has no rule of its own |
| `print`, `saveas`, `exportgraphics` | export | defined by the binding |
| Controls, callbacks, `uiwait`, `ginput`, dialogs, with events from other threads | interactive figures | not necessary: Eigenkleid has them; section 5.3 |
| An option without the warning "Figures are not displayed" | a UI displays them | the binding sets the internal mark |
| Some objects in MAT-files | state of a session | the next session shows the names of variables that were not saved |
| Output of MEX files through the output function | "Commands" | goes to the standard output |

The graphics functions of Eigenkleid are more than stubs: the objects, properties, limits and ticks exist. The UI needs a
renderer, not a second object model.

## 5. Application

```
+--------------------------------------------------------------+
| Run  Stop                                      folder  state |
+----------+--------------------------------------+------------+
| Files    | Figure 1 | Figure 2 | A | script.m    | Workbench  |
|          |                                      |            |
|          +--------------------------------------+------------+
|          | Commands                             |            |
|          | λ x = 1:3                            |            |
+----------+--------------------------------------+------------+
```

| Pane | Content |
|---|---|
| Commands | output with a size limit, prompt `λ`, the history file of `eigenkleid` with search, multi-line input, the keys of Emacs |
| Workbench | name, class, size, preview; a double-click opens the variable |
| Variable | table that reads only visible cells; other classes as text |
| Figure | one tab for each figure; zoom, pan, legend, export |
| Files | a tree of the current folder of the process; a folder is read when it is expanded, and again when it changes, at most one time each second; `cd` and `load` go through the interpreter as commands without history |
| Editor | tabs with line numbers and colors; Run saves, asks for a new look at program files, and evaluates the name of the file, or `run` for a file outside the current folder; `KREIDE_PLACE` gives the file and the line of an error |

**Figures.** The first version uses `egui_plot` for lines, markers and bars. Axes with a 3-D view,
a surface, a patch, an image or arrows use the renderer `kreide-plot` on wgpu, which does not depend on egui. It draws
into a texture with its own depth buffer and four samples for each pixel. A picture is drawn again only when its data, view or size
changes. The grid, ticks and texts are drawn by egui. The renderer gets meshes and paths from `kreide-engine`, which keeps
those with unchanged data, so that a rotation only changes the matrix.

**Contours.** The binding makes the contour matrix with marching squares. `kreide-engine` cuts each grid cell into the
bands of `contourf` with the same straight borders.

**Faces.** A face of a patch can have any shape. `Polygon.h` of Eigenkleid cuts those that are not convex into triangles.
NaN separates the parts of a face, and points inside of an even number of parts are outside, so a part in a part is a hole.
One face with NaN as its last corner is an open line. The time grows with the square of the number of corners; 5,000 need
about 0.2 seconds.

**Areas.** Each series of `area` keeps its own values, and the limits from Eigenkleid have their sums. `kreide-engine`
puts a series on the earlier ones of the same axes. A face is opaque and its border black, as in Octave.

**Mathematics in labels.** [RaTeX][ratex] (MIT) makes a picture for the window and outlines for files, for texts with
the `latex` interpreter. A text that it cannot read is shown as it is. The `tex` interpreter is a small converter for
signs, `^`, `_`, `\it` and `\color`.

**Export.** The figure is drawn again without a window, with the size of its `Position`, so hidden figures can also be
written. PNG and JPG come from the GPU. For SVG the shapes of egui are written one by one, with characters as
outlines; `svg2pdf` makes the PDF from it. 3-D axes are pictures with at least 300 dots per inch.

**Prompt.** `edit.rs` has the text, the kill ring and undo. It does the keys in their order before the text widget, which
does only the mouse, the selection and input methods. On macOS, Option makes a character: the characters of Option with B, F,
D and Y are the commands, and other ASCII characters go into the text, because some keyboards need Option for brackets.

**Menus.** `menu.rs` makes one model of all menus from the present state. On macOS, `mac.rs` shows it with `muda` 0.22 (MIT or
Apache-2.0) and changes only the items that are different. On Linux the same model is drawn in the window. The usual Cocoa
items for Copy, Undo and others need a text field of Cocoa, so these items send their keys to the text field of egui that has
the keyboard, or had it before the click on the menu. "Quit" closes the main window, so that the question about changes comes.

**Notices.** The build script of `eigenkreide` reads `cargo metadata` for the target and collects the license files of all
linked crates; equal texts are there one time. `notices/more.txt` has the parts that no crate file names, for example the
Rust library and mhchem. `eigenkleid-sys` adds Eigen, isocline and the NOTICE file of Eigenkleid without its first part.

**Two programs.** The user decided that one installation gives `ek` and `ekg`, and that no command-line mode is written in Rust.
The CMake build of `eigenkleid-sys` therefore has the target `eigenkleid-cli` too; it links the library that the shim uses, so
the library is compiled one time. The build script copies the program to the folder of `eigenkreide`. In the application of
macOS it is in `Contents/Resources/bin`: it looks for `../lib/eigenkleid`, and a folder for code cannot have text files.

**Homebrew.** A formula, not a cask: the user wants to give only sources. Homebrew permits the network only in `fetch`, so
the formula names each source of Eigenkleid with its checksum, and `OFFLINE=1` tells Cargo and CMake
(`FETCHCONTENT_FULLY_DISCONNECTED`) to use them. PCRE2, miniz and miniaudio come from Homebrew (`INSTALLED=`). Eigen does
not, because `qz` fails for some matrices with its version 5.0.1; stb and isocline have no formula. homebrew-core takes no
formula with an application bundle as its main result, so the formula installs plain programs. `eigenkreide` has a copy of its
`Info.plist` inside, which gives macOS the name for the menu and the text for the microphone, and it sets its icon when it starts.
In the Dock it has the name of its file.

**Menu Window.** Each process writes its name and folder to `<process>.name` beside its socket. The others read it every two
seconds. A choice sends "show" to the socket, and the target activates itself, because one program cannot raise the window of
another one. The Dock icon has the name as a badge. The own menu of the Dock icon is not changed, because winit owns the
delegate of the application.

**One icon for all workbenches (not done).** This needs one process for the windows and one process with an engine for each
workbench. `kreide_engine::Engine` is the right place for the cut, but its events and answers have shared memory, pictures and
channels that would have to go through a socket. `App` has one workspace, one layout and one set of dialogs, and would need
one of each for each window. The start, the lock, a crash of an engine and MCP also change.

**First start.** Without `~/.eigenkleid/config` or the folder of the default workbench, a window asks before anything is
written. The class `FirstStart` of Eigenkleid finds the files and creates them, also for the program `eigenkleid`. Both programs
share `~/.eigenkleid` (or `EIGENKLEID_PREFDIR`); the files of only this program are in its folder `eigenkreide`.

**Settings.** Theme, and a font with a size for texts and for code, in `~/.eigenkleid/eigenkreide/settings.json`. The fonts of the computer
come from `fontdb`, which reads them on a separate thread when the window for fonts opens. egui stops the program when a
font file is not valid, so each file is tested first, and a missing font gives the default. Figures use a font family of
their own and the light colors in both themes, so that the window and an exported file agree.

**Settings of `eigenkleid`.** `~/.eigenkleid/config` has the settings that both programs use: history, prompts, number format,
search path, startup script, workers and the largest array. The class `Settings` of Eigenkleid reads and writes it. The
interpreter thread uses the file and runs the script before it restores the variables, so that a saved variable stays as
it was and its class is on the path. An `exit` in the script does not save, because the variables are not restored yet.

**Editor.** `TextEdit` with a color function first. A widget with a rope and visible-line layout only if files become
too large.

### 5.1 Remote control

`eigenkreide mcp` is an MCP server on standard input and output. It is a second process that sends each tool call to a
running window through a Unix socket.

| Choice | Reason |
|---|---|
| Unix socket in a folder with mode 0700 | the tools run any code; a TCP port is open to other users and to web pages |
| A separate server process | it survives a restart of the window, and MCP clients can start it |
| Same path as the prompt | the user sees each command and its output, and can stop it |
| Work in `App::logic` | commands also run while the window is hidden |

### 5.2 Workbenches

A workbench is a folder with the files of section 3.3 and `window.json`. `bench.rs` has the names, the list of open ones and
the button "Keep as..."; `layout.rs` has the docked tabs, and `place.rs` the window.

| Question | Decision |
|---|---|
| Unit of isolation | one process for each workbench: the working directory, the MEX files and a crash belong to the process |
| Format of the variables | version 5 now. Version 7.3 when Eigenkleid can write it, because one variable is limited to 4 GB in version 5, and HDF5 can replace single variables |
| Can a user open any MAT-file as a workbench? | no, import only (`load`), so that the program never changes a data file without a command. A folder with a `workspace.mat` but without `session` is refused, because the file can belong to the user |
| Names and place | `~/.eigenkleid/workbenches/<name>`, and a path if the text has a `/`. The setting `workbench` gives another folder for `default` |
| Start | `eigenkreide --workbench <name>`, and "New Workbench" and "Open Workbench..." in the menu File, which start a process |
| Same workbench two times | the lock file has the process number. The second start sends "show" to the socket of that process, and ends |
| Window without a name | the first one has the default workbench. Others are temporary until "Keep as..." |
| Command history | common |
| MCP | `eigenkreide mcp <name>`; without a name the newest one. With `--no-mcp`, the socket takes only the signals of other windows |
| Next start | a start without arguments opens the workbenches of the last end again. Each process writes its end to `workbenches.json`; those that closed at most 10 s before the last one were open together, and also those that ended without a word |
| Place of the window | in points on macOS and in pixels on Linux. The window moves until all of it is on one screen. If no part of it is on a screen, the system selects the place. Wayland does not tell the place, so only the size is kept |
| Layout | the own format in `window.json`, because the one of egui_dock changes with its version. Figures are left out, and also files and variables that do not exist now |
| Copy of variables between windows | later: a MAT-file through the socket folder |

`load` reads version 7.3 when the build computer has the static library of HDF5, which becomes a part of the program.
HDF5 is often built without thread safety, so only one `load` runs at a time, also in the workers of a pool.

### 5.3 Controls in figures

The object model, the callbacks and the layout are in Eigenkleid. The window draws the controls and sends what the user
does. State: controls, menus, `ginput` and dialogs work. `pulse_demod.m` and `slice_2d.m` of Spinach are tested.

| Topic | Decision |
|---|---|
| Place | above the axes, in the same figure tab or figure window, in the order of the tree: a panel, then its content |
| Data | the snapshot of a figure has a list `Controls`: kind, rectangle in points, text, value, colors, font size |
| Layout | only Eigenkleid computes it (units, panels, `uigridlayout`), because programs read the same numbers. The window sends the size of the figure after a change, and stretches the old rectangles until the new ones come |
| Look | native egui widgets with the light colors of figures. Colors of the program are used when they are set |
| Classic slider | an own widget with arrows: egui has no slider with a small and a large step, and programs use `SliderStep` |
| Values | each event has a number. The window shows the value of the user until the interpreter tells that this event is done, so that a slider does not jump back |
| Text field | sends its text at Enter or when it loses the keyboard; Escape restores the old text |
| Keyboard | a field that is clicked keeps the keyboard. The prompt gets typed text only when nothing else has the keyboard |
| Moving a knob | sends events with `end` false, and one with `end` true. Events of a movement that wait become one, in Eigenkleid |
| Close | the close button sends an event for `CloseRequestFcn`; the tab goes away when the figure is deleted. This must also work during `uiwait` |
| `ginput` | Eigenkleid sets `Pointer` to `crosshair` and uses the usual mouse and key events. The cursor becomes a cross, and a note tells how to end. A click gives data units, also on log axes and in images seen from above. Zoom and pan are off during this time |
| Mouse and keys | the axes under the pointer are the target, or the figure. A figure takes the keyboard after a click, and only when the program can use keys. A callback for the wheel takes the wheel, and callbacks for the mouse turn zoom and pan off |
| Tables | the snapshot has the texts of at most 200 000 cells, and is made again only after a change |
| Scroll bars | a container with `Scrollable` cuts its content. The bars and the wheel send the new place; Eigenkleid moves the content |
| `pause` without a time | the pane "Commands" shows "Press a key to continue", and the next key goes to the program and not to the prompt |
| `input`, `menu`, `keyboard` | the interpreter sends the question with a number and waits; callbacks run and Stop works during this time. The question replaces the prompt in "Commands", and `Engine::answer` gives the line. A callback can ask during a question; the last question gets its answer first |
| `clipboard` | the interpreter asks the window, because only the window can use the clipboard on all systems. Workers of a pool keep a text of their own |
| Callbacks | run between commands. A callback that needs more than 0.3 s is shown as running, and Stop ends it |
| Dialogs | file dialogs of the system with the crate `rfd`, on the main thread; questions, fields, lists and messages as egui windows |
| Requests | they never block the window. The answer is an event, and Stop ends the wait |
| Export | a file does not contain the controls |

| Default, not yet confirmed by the operator | Choice |
|---|---|
| Where does a `uifigure` open? | in a window of its own with the size of its `Position`, because its layout is in pixels. A `waitbar` too. Other figures stay docked tabs |
| `uimenu` | a menu bar at the upper edge of the figure |
| Do controls follow the dark theme? | no, figures stay light |

Missing here: bold text and font names, dialogs that block the other windows, and the point of an object in a turned 3-D
view for `ButtonDownFcn`. Missing in Eigenkleid: styles of table cells, sorting by the user, check boxes in trees, toolbars,
`uisetcolor` and `uisetfont`.

First programs: `pulse_demod.m` (buttons, field, slider, `uiwait`), `slice_2d.m` and `int_2d.m` (`ginput`), `gslice.m`
(`uigetfile`), `fig2tiles.m` (`uipanel`, `SizeChangedFcn`) of Spinach.

### 5.4 Groups and transforms

Eigenkleid keeps the objects, the `Matrix` property and the automatic limits. This program draws the children.

| Part | Decision |
|---|---|
| Walk | `group.rs` gives the objects of an axes to the 2-D and the 3-D part. It enters groups, transforms and plots of graphs at any depth and multiplies the matrices, the outer one on the left |
| 2-D | the matrix changes the points in the snapshot. Bars, areas, stems and error bars below a transform become polygons and lines, so that they can turn |
| 3-D | a mesh keeps its data and has a place. A new matrix writes the corners again and keeps the triangles and colors. The change is made with double precision before the logarithm of an axis |
| 3-D or 2-D | solid objects and `ZData` in groups count too. A matrix that moves points out of the plane does not change the view |
| Limits | those of Eigenkleid, which use the changed corners of each shape |
| Visible | a hidden group hides its children (as in Octave) |
| `HandleVisibility` | "off" removes the entry in the legend, and the object is drawn (as in Octave) |
| Legend | one entry for a group with a `DisplayName`; the names of its children are not used (as in Octave) |
| Constant lines | a transform does not move them |
| Scatter plots | points with their own colors or sizes use the 3-D part, also in a flat view. With bars, areas, error bars or a right axis they stay in the 2-D part, with one color and size |

Missing in Eigenkleid: `makehgtform`, clicks on objects below a transform, and the `ButtonDownFcn` of a group for a click on
its child.

## 6. Crates

| Crate | Content | Depends on |
|---|---|---|
| `eigenkleid-sys` | C API (C++), CMake build of Eigenkleid, raw declarations | Eigenkleid |
| `kreide-engine` | trait `Engine`, interpreter thread, snapshots; no UI | `eigenkleid-sys` |
| `eigenkreide` | the program | `kreide-engine`, `kreide-plot`, egui |
| `kreide-plot` | wgpu renderer for 3-D axes and images | `kreide-engine` (data types), wgpu |

The Eigenkleid sources are the git submodule `vendor/Eigenkleid` at a pinned commit, which moves only on purpose and after
the tests pass. `EIGENKLEID_DIR` gives a different folder. The first build downloads Eigen, PCRE2, miniaudio, stb and
miniz, and links them into the program. The program exports the MEX C functions, because MEX files take them from the
main program. A test compiles and calls a MEX file (macOS only).
The folder of the interpreter is the folder of the process, so one process can hold only one interpreter.

## 7. Milestones

1. **Prompt:** window, output, history, Stop, workspace list.
2. **Variables:** tables with visible cells only.
3. **2-D figures:** docked tabs; lines, markers, bars, titles, legends, limits, grid, logarithmic axes.
4. **Renderer `kreide-plot`:** surfaces, images, scatter, export, LaTeX labels.
5. **Editor:** files, syntax colors, "run file" and "run selection", errors with line numbers.
6. **Comfort:** file browser, completion, saved layout, callbacks of figures, packages for macOS and Linux.

State on 2026-12-25:

| Milestone | Works | Missing |
|---|---|---|
| 1 | prompt with Emacs keys and history search, output, completion with the code of `eigenkleid` (`Eigenkleid/LineEdit.h`), saved workspace and working directory, `exit`, themes, font selection, Stop for loops, output, `drawnow` and `pause` | Stop between statements without a loop and in long functions |
| 2 | tables of numeric, logical and cell arrays; a double-click on a cell prepares an assignment | views for structures and tables; numeric cells show 5 digits |
| 3 | line, stair, stem, scatter, bar, histogram, area, error bar, constant line, text; limits, log axes, legend, `subplot` | bars on a logarithmic axis, marker colors for each point, legend position |
| 4 | surface, mesh, patch, image, contour, 3-D lines, markers and arrows, transparency, one light, color map, color bar, rotation, zoom, view in the interpreter, LaTeX labels, export as PNG, JPG, SVG and PDF | custom place of the color bar, material properties, `getframe`, `savefig`, LaTeX in tick labels |

A test on the Linux computer belongs to each milestone, first to milestone 1: X11, Wayland, two windows, MEX.
All tests and `make package` of commit `4f846ad` passed on Fedora 44 with a software renderer. The tests of a program share
one Vulkan instance, because one instance for each test made them crash at random. Real windows on Linux are not tested.
The Linux package needs the glibc of the build computer or a later one, and does not contain the headers for `mex`.

## 8. Open questions

| Question | Proposed default |
|---|---|
| License of the UI | MPL 2.0, as Eigenkleid and Eigen have; the parts from other authors have permissive licenses |
| May the C API and the interrupt flag move into Eigenkleid? | yes, after milestone 3 |
| Eigenkleid as a neighbor folder or a git submodule? | submodule at a pinned commit; `EIGENKLEID_DIR` for a different folder |
| Limit of the save while the program runs | 64 MB of variables |
| Settings that `eigenkleid` and this program share | `~/.eigenkleid/config`, section 5 |
| Is Windows a target? | not before milestone 6 |
| Name of the program | `eigenkreide` |

[egui-rel]: https://github.com/emilk/egui/releases
[gpui-crate]: https://crates.io/crates/gpui/versions
[gpui]: https://github.com/zed-industries/gpui
[gpui-breaking]: https://github.com/zed-industries/gpui/tree/main/release_notes/breaking
[gpui-linux]: https://github.com/zed-industries/gpui/blob/main/docs/src/platforms/linux.md
[gpui-a11y]: https://github.com/zed-industries/gpui/blob/main/docs/src/app/accessibility.md
[gpui-14]: https://github.com/zed-industries/gpui/issues/14
[gpui-36]: https://github.com/zed-industries/gpui/issues/36
[gpui-103]: https://github.com/zed-industries/gpui/issues/103
[gpui-125]: https://github.com/zed-industries/gpui/issues/125
[gpui-466]: https://github.com/zed-industries/gpui/discussions/466
[kit]: https://github.com/longbridge/gpui-kit
[egui-1016]: https://github.com/emilk/egui/issues/1016
[egui-1563]: https://github.com/emilk/egui/issues/1563
[egui-5145]: https://github.com/emilk/egui/issues/5145
[egui-9054]: https://github.com/emilk/egui/issues/9054
[egui-9342]: https://github.com/emilk/egui/issues/9342
[egui-dock]: https://github.com/anhosh/egui_dock
[egui-crates]: https://github.com/rerun-io/egui_crates
[egui-plot]: https://github.com/emilk/egui_plot
[rerun]: https://github.com/rerun-io/rerun
[ratex]: https://github.com/erweixin/RaTeX
