// SPDX-License-Identifier: MPL-2.0
//! Raw declarations of `shim/kreide.h`.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

pub const VERSION: &str = env!("EIGENKLEID_VERSION");
/// Empty when the sources have no git repository.
pub const COMMIT: &str = env!("EIGENKLEID_COMMIT");
/// The program can read MAT-files of version 7.3.
pub const HDF5: bool = !env!("EIGENKLEID_HDF5").is_empty();
/// The notices of the parts of Eigenkleid from other authors.
pub const NOTICES: &str = include_str!(concat!(env!("OUT_DIR"), "/notices.txt"));

#[repr(C)]
pub struct kreide_engine {
    _private: [u8; 0],
}
#[repr(C)]
pub struct kreide_value {
    _private: [u8; 0],
}
#[repr(C)]
pub struct kreide_object {
    _private: [u8; 0],
}

pub const KREIDE_OUTPUT: c_int = 0;
pub const KREIDE_ERROR: c_int = 1;
pub const KREIDE_REFRESH: c_int = 2;
pub const KREIDE_CLEAR: c_int = 3;
pub const KREIDE_EXPORT: c_int = 4;
pub const KREIDE_LEAVE: c_int = 5;
pub const KREIDE_REQUEST: c_int = 6;
pub const KREIDE_WITHDRAW: c_int = 7;
pub const KREIDE_PAUSE: c_int = 8;
pub const KREIDE_PLACE: c_int = 9;
pub const KREIDE_READ: c_int = 10;
pub const KREIDE_READ_END: c_int = 11;
pub const KREIDE_COPY: c_int = 12;
pub const KREIDE_PASTE: c_int = 13;
pub const KREIDE_OK: c_int = 0;
pub const KREIDE_FAILED: c_int = 1;
pub const KREIDE_INTERRUPTED: c_int = 2;
pub const KREIDE_INCOMPLETE: c_int = 3;
pub const KREIDE_EXIT: c_int = 4;
pub const KREIDE_LARGE: c_int = 5;
pub const KREIDE_NUMERIC: c_int = 1;
pub const KREIDE_LOGICAL: c_int = 2;
pub const KREIDE_CHAR: c_int = 3;
pub const KREIDE_CELL: c_int = 4;
pub const KREIDE_TEXT: c_int = 0;
pub const KREIDE_TIP: c_int = 1;
pub const KREIDE_ITEMS: c_int = 2;
pub const KREIDE_SELECTED: c_int = 3;

#[repr(C)]
pub struct kreide_queue {
    _private: [u8; 0],
}
#[repr(C)]
pub struct kreide_first {
    _private: [u8; 0],
}
#[repr(C)]
pub struct kreide_history {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Debug)]
pub struct kreide_input {
    pub kind: c_int,
    pub object: u64,
    pub values: *const f64,
    pub count: usize,
    pub rows: usize,
    pub cell: [c_int; 2],
    pub texts: c_int,
    pub text: *const c_char,
    pub length: usize,
    pub x: f64,
    pub y: f64,
    pub button: c_int,
    pub twice: c_int,
    pub placed: c_int,
    pub data: [f64; 2],
    pub amount: f64,
    pub character: *const c_char,
    pub key: *const c_char,
    pub modifiers: c_int,
    pub cancelled: c_int,
}

#[repr(C)]
#[derive(Debug, Default)]
pub struct kreide_view {
    pub kind: c_int,
    pub on: c_int,
    pub visible: c_int,
    pub enabled: c_int,
    pub editable: c_int,
    pub multiline: c_int,
    pub multiple: c_int,
    pub transparent: c_int,
    pub border: c_int,
    pub open: c_int,
    pub align: c_int,
    pub value: f64,
    pub minimum: f64,
    pub maximum: f64,
    pub step: [f64; 2],
    pub font: f64,
    pub color: [f64; 3],
    pub background: [f64; 3],
    pub area: [f64; 4],
}

#[repr(C)]
#[derive(Debug, Default)]
pub struct kreide_scroll {
    pub shown: [f64; 4],
    pub whole: [f64; 4],
    pub at: [f64; 2],
}

pub type kreide_event_fn = extern "C" fn(*mut c_void, c_int, *const c_char, usize);
pub type kreide_text_fn = extern "C" fn(*mut c_void, *const c_char, usize);

unsafe extern "C" {
    pub fn kreide_new(on_event: kreide_event_fn, user: *mut c_void) -> *mut kreide_engine;
    pub fn kreide_free(e: *mut kreide_engine);
    pub fn kreide_eval(e: *mut kreide_engine, code: *const c_char, length: usize) -> c_int;
    pub fn kreide_check(code: *const c_char, length: usize) -> c_int;
    pub fn kreide_interrupt(e: *mut kreide_engine);
    pub fn kreide_interrupt_cleanup(e: *mut kreide_engine);
    pub fn kreide_timer_seconds(e: *const kreide_engine) -> f64;
    pub fn kreide_small_blocks() -> c_int;
    pub fn kreide_idle(e: *mut kreide_engine) -> c_int;
    pub fn kreide_events(e: *mut kreide_engine) -> *mut kreide_queue;
    pub fn kreide_events_free(q: *mut kreide_queue);
    pub fn kreide_events_waiting(q: *const kreide_queue) -> usize;
    pub fn kreide_events_done(q: *const kreide_queue) -> u64;
    pub fn kreide_post(q: *mut kreide_queue, input: *const kreide_input) -> u64;
    pub fn kreide_answer(q: *mut kreide_queue, number: u64, text: *const c_char, length: usize);
    pub fn kreide_folder(e: *mut kreide_engine, path: *const c_char);
    pub fn kreide_install_folder(e: *mut kreide_engine, path: *const c_char);
    pub fn kreide_names(e: *mut kreide_engine, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_complete(
        e: *mut kreide_engine,
        text: *const c_char,
        length: usize,
        f: kreide_text_fn,
        user: *mut c_void,
    ) -> usize;
    pub fn kreide_rehash(e: *mut kreide_engine);
    pub fn kreide_path(e: *mut kreide_engine, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_history_open(file: *const c_char, limit: usize) -> *mut kreide_history;
    pub fn kreide_history_free(h: *mut kreide_history);
    pub fn kreide_history_read(h: *mut kreide_history, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_history_add(h: *mut kreide_history, text: *const c_char, length: usize);
    pub fn kreide_old_variables(f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_user_folder(f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_default_workbench(f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_first_look() -> *mut kreide_first;
    pub fn kreide_first_free(f: *mut kreide_first);
    pub fn kreide_first_get(first: *mut kreide_first, key: *const c_char, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_first_turn(first: *mut kreide_first, key: *const c_char, on: c_int);
    pub fn kreide_first_select(first: *mut kreide_first, folder: *const c_char, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_first_create(first: *mut kreide_first, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_settings_file(f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_settings_get(file: *const c_char, key: *const c_char, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_settings_set(
        file: *const c_char,
        key: *const c_char,
        values: *const *const c_char,
        count: usize,
        f: kreide_text_fn,
        user: *mut c_void,
    );
    pub fn kreide_settings_start(
        e: *mut kreide_engine,
        file: *const c_char,
        startup: kreide_text_fn,
        user: *mut c_void,
    );
    pub fn kreide_settings_apply(e: *mut kreide_engine, file: *const c_char, key: *const c_char);
    pub fn kreide_exit_code(e: *const kreide_engine) -> c_int;
    pub fn kreide_save(
        e: *mut kreide_engine,
        path: *const c_char,
        most: usize,
        skipped: kreide_text_fn,
        user: *mut c_void,
    ) -> c_int;
    pub fn kreide_load(e: *mut kreide_engine, path: *const c_char) -> c_int;
    pub fn kreide_get(e: *mut kreide_engine, name: *const c_char) -> *mut kreide_value;

    pub fn kreide_call(e: *mut kreide_engine, function: *const c_char, argument: f64) -> *mut kreide_value;

    pub fn kreide_value_free(v: *mut kreide_value);
    pub fn kreide_value_kind(v: *const kreide_value) -> c_int;
    pub fn kreide_value_complex(v: *const kreide_value) -> c_int;
    pub fn kreide_value_sparse(v: *const kreide_value) -> c_int;
    pub fn kreide_value_numel(v: *const kreide_value) -> usize;
    pub fn kreide_value_dims(v: *const kreide_value, dims: *mut usize, capacity: usize) -> usize;
    pub fn kreide_value_data(v: *const kreide_value) -> *const c_void;
    pub fn kreide_value_read(v: *const kreide_value, first: usize, count: usize, re: *mut f64, im: *mut f64) -> usize;
    pub fn kreide_value_class(v: *const kreide_value, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_value_text(v: *const kreide_value, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_value_cell(v: *const kreide_value, k: usize) -> *mut kreide_value;

    pub fn kreide_root(e: *mut kreide_engine) -> *mut kreide_object;
    pub fn kreide_object_free(o: *mut kreide_object);
    pub fn kreide_ticks(limits: *const f64, log: c_int, parts: f64, out: *mut f64, count: usize) -> usize;
    pub fn kreide_triangles(points: *const f64, count: usize) -> *mut kreide_value;
    pub fn kreide_object_side(o: *const kreide_object) -> c_int;
    pub fn kreide_side_value(o: *const kreide_object, which: usize) -> *mut kreide_value;
    pub fn kreide_side_limits(o: *const kreide_object, limits: *mut f64) -> c_int;
    pub fn kreide_object_id(o: *const kreide_object) -> u64;
    pub fn kreide_object_view(o: *const kreide_object, v: *mut kreide_view) -> c_int;
    pub fn kreide_object_words(o: *const kreide_object, which: c_int, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_object_revision(o: *const kreide_object) -> u64;
    pub fn kreide_object_scroll(o: *const kreide_object, s: *mut kreide_scroll) -> c_int;
    pub fn kreide_object_table(o: *const kreide_object, most: usize, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_object_number(o: *const kreide_object) -> c_int;
    pub fn kreide_object_type(o: *const kreide_object, f: kreide_text_fn, user: *mut c_void);
    pub fn kreide_object_children(o: *const kreide_object) -> usize;
    pub fn kreide_object_child(o: *const kreide_object, k: usize) -> *mut kreide_object;
    pub fn kreide_object_get(o: *const kreide_object, property: *const c_char) -> *mut kreide_value;
    pub fn kreide_object_set(o: *mut kreide_object, property: *const c_char, v: *const f64, n: usize);
    pub fn kreide_object_set_text(o: *mut kreide_object, property: *const c_char, text: *const c_char);
    pub fn kreide_fail(e: *mut kreide_engine, text: *const c_char, length: usize);
    pub fn kreide_paste(e: *mut kreide_engine, text: *const c_char, length: usize);
    pub fn kreide_value_object(v: *const kreide_value) -> *mut kreide_object;
}
