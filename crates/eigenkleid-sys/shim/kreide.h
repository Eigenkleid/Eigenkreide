// Eigenkreide: C interface of Eigenkleid.
// SPDX-License-Identifier: MPL-2.0
#ifndef KREIDE_H
#define KREIDE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct kreide_engine kreide_engine;  // used by one thread, except for the interrupts
typedef struct kreide_value kreide_value;    // a snapshot; any thread can read and free it
typedef struct kreide_object kreide_object;  // a graphics object; only for the thread of the engine

enum { KREIDE_OUTPUT = 0, KREIDE_ERROR = 1, KREIDE_REFRESH = 2, KREIDE_CLEAR = 3, KREIDE_EXPORT = 4, KREIDE_LEAVE = 5, KREIDE_REQUEST = 6, KREIDE_WITHDRAW = 7, KREIDE_PAUSE = 8 /* "1" or "0" */, KREIDE_PLACE = 9 /* of the last error: line, line break, file or nothing */,
       KREIDE_READ = 10 /* a number, line break, prompt */, KREIDE_READ_END = 11 /* the number */, KREIDE_COPY = 12, KREIDE_PASTE = 13 };
enum { KREIDE_OK = 0, KREIDE_FAILED = 1, KREIDE_INTERRUPTED = 2, KREIDE_INCOMPLETE = 3, KREIDE_EXIT = 4, KREIDE_LARGE = 5 };
enum { KREIDE_OTHER = 0, KREIDE_NUMERIC = 1, KREIDE_LOGICAL = 2, KREIDE_CHAR = 3, KREIDE_CELL = 4 };

// What the user did; kind is a value of Eigenkleid::ui::Event::Kind.
typedef struct kreide_input {
  int kind;
  uint64_t object;       // or the number of the request that gets the reply
  const double* values;  // the value of a control, or the indices of a reply
  size_t count, rows;  // the values have columns with this number of rows; 0 is a row
  int cell[2];         // the changed cell of a table, from 1
  int texts;  // the value is the text, or the reply has texts with the character 31 between them
  const char* text;
  size_t length;
  double x, y;  // a point from the lower left corner, or the new size of a figure
  int button, twice;
  int placed;  // data has the point in the axes
  double data[2];
  double amount;
  const char *character, *key;
  int modifiers;  // 1 shift, 2 control, 4 alt, 8 command
  int cancelled;
} kreide_input;

// kind is a value of Eigenkleid::ui::View::Kind; area is from the lower left corner of the figure.
typedef struct kreide_view {
  int kind, on, visible, enabled, editable, multiline, multiple, transparent, border, open;
  int align;  // 0 left, 1 center, 2 right
  double value, minimum, maximum, step[2], font, color[3], background[3], area[4];
} kreide_view;
// shown is the visible part in the figure, whole all the contents, and at the corner of the visible part.
typedef struct kreide_scroll {
  double shown[4], whole[4], at[2];
} kreide_scroll;
enum { KREIDE_TEXT = 0, KREIDE_TIP = 1, KREIDE_ITEMS = 2, KREIDE_SELECTED = 3 };

typedef struct kreide_history kreide_history;  // used by one thread at a time
typedef struct kreide_first kreide_first;
typedef struct kreide_queue kreide_queue;  // any thread can use it, also after the end of the engine

typedef void (*kreide_event_fn)(void* user, int kind, const char* text, size_t length);
typedef void (*kreide_text_fn)(void* user, const char* text, size_t length);

kreide_engine* kreide_new(kreide_event_fn on_event, void* user);
void kreide_free(kreide_engine*);
int kreide_eval(kreide_engine*, const char* code, size_t length);
int kreide_exit_code(const kreide_engine*);              // after KREIDE_EXIT, which exit and quit give
int kreide_check(const char* code, size_t length);  // KREIDE_OK, KREIDE_FAILED or KREIDE_INCOMPLETE
void kreide_interrupt(kreide_engine*);                 // from any thread; cleanup tasks run to their end
void kreide_interrupt_cleanup(kreide_engine*);         // from any thread; stops the cleanup task that runs
double kreide_timer_seconds(const kreide_engine*);  // until a timer of the program is due; infinity without one
int kreide_small_blocks(void);  // 1 when the program keeps lists of free small blocks
int kreide_idle(kreide_engine*);  // callbacks that wait while no command runs; the result is as for kreide_eval
kreide_queue* kreide_events(kreide_engine*);
void kreide_events_free(kreide_queue*);
size_t kreide_events_waiting(const kreide_queue*);
uint64_t kreide_events_done(const kreide_queue*);             // the number up to which all events are done
uint64_t kreide_post(kreide_queue*, const kreide_input* input);  // the number of the event, from 1
// The line for KREIDE_READ with this number; null is the end of the input. The last one that began gets its line first.
void kreide_answer(kreide_queue*, uint64_t number, const char* text, size_t length);
void kreide_folder(kreide_engine*, const char* path);  // also the folder of the process

void kreide_install_folder(kreide_engine*, const char* path);  // the folder that matlabroot gives

void kreide_names(kreide_engine*, kreide_text_fn, void* user);  // of the variables
// What can stand at the end of the text. The function gets the longest common prefix of the candidates, and then each
// candidate and its kind, one after the other. They replace the text from the result on.
size_t kreide_complete(kreide_engine*, const char* text, size_t length, kreide_text_fn, void* user);

void kreide_rehash(kreide_engine*);  // files have new text
void kreide_path(kreide_engine*, kreide_text_fn, void* user);  // the folders of the search path

kreide_history* kreide_history_open(const char* file, size_t limit);  // null is the file of the program eigenkleid
void kreide_history_free(kreide_history*);
void kreide_history_read(kreide_history*, kreide_text_fn, void* user);  // the entries that were not read yet
void kreide_history_add(kreide_history*, const char* text, size_t length);

void kreide_old_variables(kreide_text_fn, void* user);      // warnings for variables of the environment with an old name
void kreide_user_folder(kreide_text_fn, void* user);        // the folder with the settings, the history and the workbenches
void kreide_default_workbench(kreide_text_fn, void* user);  // the folder of the default workbench

// The question before the first start creates files; only kreide_first_create writes.
kreide_first* kreide_first_look(void);
void kreide_first_free(kreide_first*);
void kreide_first_get(kreide_first*, const char* key, kreide_text_fn, void* user);  // the texts of a value; "1" is true
void kreide_first_turn(kreide_first*, const char* key, int on);
void kreide_first_select(kreide_first*, const char* folder, kreide_text_fn, void* user);  // gives the error, if there is one
void kreide_first_create(kreide_first*, kreide_text_fn, void* user);                      // gives the error, if there is one

// The settings file that this program shares with eigenkleid.
void kreide_settings_file(kreide_text_fn, void* user);  // its name, or an empty text for no file
void kreide_settings_get(const char* file, const char* key, kreide_text_fn, void* user);  // the correct values
// No values give the usual ones back. The function gets the error, if there is one.
void kreide_settings_set(const char* file, const char* key, const char* const* values, size_t count, kreide_text_fn, void* user);
void kreide_settings_start(kreide_engine*, const char* file, kreide_text_fn startup, void* user);  // gives the script to run
void kreide_settings_apply(kreide_engine*, const char* file, const char* key);                 // after a change of the key

// Writes all variables to a MAT-file. skipped gets "name (class)" for each variable that such a file cannot hold.
// KREIDE_LARGE, and no file, when there are more bytes than most; 0 is no limit.
int kreide_save(kreide_engine*, const char* path, size_t most, kreide_text_fn skipped, void* user);
int kreide_load(kreide_engine*, const char* path);  // sends an event for an error
kreide_value* kreide_get(kreide_engine*, const char* name);  // null when there is no such variable

void kreide_value_free(kreide_value*);
int kreide_value_kind(const kreide_value*);
int kreide_value_complex(const kreide_value*);
int kreide_value_sparse(const kreide_value*);
size_t kreide_value_numel(const kreide_value*);
size_t kreide_value_dims(const kreide_value*, size_t* dims, size_t capacity);  // gives the number of dimensions
const void* kreide_value_data(const kreide_value*);                            // identity of the data, to find changes
size_t kreide_value_read(const kreide_value*, size_t first, size_t count, double* re, double* im);
void kreide_value_class(const kreide_value*, kreide_text_fn, void* user);
void kreide_value_text(const kreide_value*, kreide_text_fn, void* user);  // the text of a char array, else the display
kreide_value* kreide_value_cell(const kreide_value*, size_t k);

kreide_value* kreide_call(kreide_engine*, const char* function, double argument);  // null when it fails

// KREIDE_LEAVE comes before exit clears the variables; kreide_save then writes those of the base workspace.
// The text of KREIDE_EXPORT has lines: figure id, axes id or 0, dots per inch, 1 to crop, file.
void kreide_fail(kreide_engine*, const char* text, size_t length);  // the error of an export or the clipboard, during its event
void kreide_paste(kreide_engine*, const char* text, size_t length);  // the text of the clipboard, during KREIDE_PASTE

kreide_object* kreide_root(kreide_engine*);
void kreide_object_free(kreide_object*);
// The ticks between limits, for about this many parts of the axis; gives their number.
size_t kreide_ticks(const double limits[2], int log, double parts, double* out, size_t count);
// Triangles that cover the points inside of an odd number of loops: a matrix with the six coordinates of a triangle in
// each column. NaN separates the loops in the count pairs of points; the loops can cross.
kreide_value* kreide_triangles(const double* points, size_t count);
// The sides of yyaxis: 1 left, 2 right, 0 without them; for axes the active side.
int kreide_object_side(const kreide_object*);
// A value that the axes keep for the side that is not active; NULL without it. 1 YTick, 2 YTickLabel, 4 YScale,
// 5 YDir, 6 YColor, 8 YLabel, 13 YTickMode, 14 YTickLabelMode.
kreide_value* kreide_side_value(const kreide_object*, size_t which);
int kreide_side_limits(const kreide_object*, double limits[2]);  // of the side that is not active; 1 when set by hand
uint64_t kreide_object_id(const kreide_object*);  // never used again for another object
int kreide_object_view(const kreide_object*, kreide_view*);  // for all objects with a place; 0 when it fails
void kreide_object_words(const kreide_object*, int which, kreide_text_fn, void* user);
uint64_t kreide_object_revision(const kreide_object*);         // grows with each change
int kreide_object_scroll(const kreide_object*, kreide_scroll*);  // of a container; 0 when it has no scroll bars
// A table as texts; the first character is the meaning: r rows, f flags, m mode, s stripe, c column, x chosen cell,
// n name of a row, t cell row by row. There are at most this many cells.
void kreide_object_table(const kreide_object*, size_t most, kreide_text_fn, void* user);
int kreide_object_number(const kreide_object*);
void kreide_object_type(const kreide_object*, kreide_text_fn, void* user);
size_t kreide_object_children(const kreide_object*);
kreide_object* kreide_object_child(const kreide_object*, size_t k);  // from the oldest
kreide_value* kreide_object_get(const kreide_object*, const char* property);
void kreide_object_set(kreide_object*, const char* property, const double* v, size_t n);  // a row
void kreide_object_set_text(kreide_object*, const char* property, const char* text);
kreide_object* kreide_value_object(const kreide_value*);

#ifdef __cplusplus
}
#endif
#endif
