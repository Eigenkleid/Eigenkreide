// SPDX-License-Identifier: MPL-2.0
use eigenkleid_sys::*;
use std::{
    ffi::{c_char, c_void},
    fmt,
    ptr::NonNull,
    sync::Arc,
};

const MAX_TEXT: usize = 100_000;
const MAX_CELLS: usize = 10_000;

extern "C" fn collect(user: *mut c_void, text: *const c_char, length: usize) {
    let bytes = if length == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(text.cast::<u8>(), length) } };
    unsafe { &mut *user.cast::<Vec<String>>() }.push(String::from_utf8_lossy(bytes).into_owned());
}
pub(crate) fn texts(f: impl FnOnce(kreide_text_fn, *mut c_void)) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    f(collect, (&raw mut out).cast());
    out
}
pub(crate) fn text(f: impl FnOnce(kreide_text_fn, *mut c_void)) -> String {
    texts(f).pop().unwrap_or_default()
}

/// A value of the interpreter; it can hold any class, so it stays on the interpreter thread.
pub(crate) struct Value(NonNull<kreide_value>);

impl Drop for Value {
    fn drop(&mut self) {
        unsafe { kreide_value_free(self.0.as_ptr()) }
    }
}
impl Value {
    pub fn new(p: *mut kreide_value) -> Option<Self> {
        NonNull::new(p).map(Self)
    }
    pub fn raw(&self) -> *const kreide_value {
        self.0.as_ptr()
    }
    pub fn numel(&self) -> usize {
        unsafe { kreide_value_numel(self.raw()) }
    }
    pub fn kind(&self) -> i32 {
        unsafe { kreide_value_kind(self.raw()) }
    }
    pub fn dims(&self) -> Vec<usize> {
        let mut d = vec![0; unsafe { kreide_value_dims(self.raw(), std::ptr::null_mut(), 0) }];
        unsafe { kreide_value_dims(self.raw(), d.as_mut_ptr(), d.len()) };
        d
    }
    pub fn class(&self) -> String {
        text(|f, u| unsafe { kreide_value_class(self.raw(), f, u) })
    }
    pub fn text(&self) -> String {
        text(|f, u| unsafe { kreide_value_text(self.raw(), f, u) })
    }
    pub fn data(&self) -> usize {
        unsafe { kreide_value_data(self.raw()) as usize }
    }
    pub fn cell(&self, k: usize) -> Option<Value> {
        Value::new(unsafe { kreide_value_cell(self.raw(), k) })
    }
    pub fn is_number(&self) -> bool {
        matches!(self.kind(), KREIDE_NUMERIC | KREIDE_LOGICAL)
    }
    pub fn reals(&self) -> Vec<f64> {
        let mut v = vec![0.0; self.numel()];
        let n = unsafe { kreide_value_read(self.raw(), 0, v.len(), v.as_mut_ptr(), std::ptr::null_mut()) };
        v.truncate(n);
        v
    }
}

/// A numeric or logical array that shares its data with the interpreter.
#[derive(Clone)]
pub struct Numeric(Arc<Value>);

// The data is never changed while a handle exists (copy on write), and the reference count is atomic.
unsafe impl Send for Numeric {}
unsafe impl Sync for Numeric {}

impl fmt::Debug for Numeric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Numeric({})", size_text(&self.0.dims()))
    }
}
impl Numeric {
    pub fn is_complex(&self) -> bool {
        unsafe { kreide_value_complex(self.0.raw()) != 0 }
    }
    /// Element k in column order, as real and imaginary part.
    pub fn get(&self, k: usize) -> Option<(f64, f64)> {
        let (mut re, mut im) = (0.0, 0.0);
        (unsafe { kreide_value_read(self.0.raw(), k, 1, &mut re, &mut im) } == 1).then_some((re, im))
    }
    /// The text of element k for a table.
    pub fn show(&self, k: usize) -> String {
        match self.get(k) {
            None => String::new(),
            Some((re, _)) if !self.is_complex() => number(re),
            Some((re, im)) => {
                format!("{} {} {}i", number(re), if im.is_sign_negative() { '-' } else { '+' }, number(im.abs()))
            }
        }
    }
}

fn number(x: f64) -> String {
    if x.is_nan() {
        "NaN".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Inf".into() } else { "-Inf".into() }
    } else if x == x.trunc() && x.abs() < 1e10 {
        format!("{x:.0}")
    } else if (1e-3..1e5).contains(&x.abs()) {
        format!("{x:.4}")
    } else {
        format!("{x:.4e}")
    }
}

pub fn size_text(dims: &[usize]) -> String {
    dims.iter().map(usize::to_string).collect::<Vec<_>>().join("×")
}

#[derive(Clone, Debug)]
pub enum Content {
    Numeric(Numeric),
    /// The text of each element in column order; only the first ones of a large cell array.
    Cells(Vec<String>),
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Variable {
    pub name: String,
    pub class: String,
    pub dims: Vec<usize>,
    pub preview: String,
    pub content: Content,
}

impl Variable {
    pub(crate) fn new(name: String, v: Value) -> Self {
        let (class, dims) = (v.class(), v.dims());
        let sparse = unsafe { kreide_value_sparse(v.raw()) } != 0;
        let class = if sparse { format!("sparse {class}") } else { class };
        let summary = format!("{} {class}", size_text(&dims));
        let n = v.numel();
        match v.kind() {
            KREIDE_NUMERIC | KREIDE_LOGICAL => {
                #[allow(clippy::arc_with_non_send_sync)] // Numeric is Send and Sync
                let a = Numeric(Arc::new(v));
                let row = dims.len() == 2 && dims[0] == 1;
                let preview = match n {
                    1 => a.show(0),
                    2..=8 if row && !sparse => {
                        format!("[{}]", (0..n).map(|k| a.show(k)).collect::<Vec<_>>().join(" "))
                    }
                    _ => summary,
                };
                Self { name, class, dims, preview, content: Content::Numeric(a) }
            }
            KREIDE_CELL => {
                let show = |k| v.cell(k).map(|e| one_line(&brief(&e))).unwrap_or_default();
                let cells = (0..n.min(MAX_CELLS)).map(show).collect();
                Self { name, class, dims, preview: summary, content: Content::Cells(cells) }
            }
            kind => {
                let text: String = v.text().chars().take(MAX_TEXT).collect();
                let inline =
                    kind == KREIDE_CHAR || class == "string" || class == "function_handle" || is_short(&class, n);
                let preview = if inline { one_line(&text) } else { summary };
                Self { name, class, dims, preview, content: Content::Text(text) }
            }
        }
    }
}

/// Whether the text of a date, a time or categories is short enough for one line.
fn is_short(class: &str, count: usize) -> bool {
    (1..=3).contains(&count) && matches!(class, "datetime" | "duration" | "calendarDuration" | "categorical")
}

fn brief(v: &Value) -> String {
    match v.kind() {
        KREIDE_CHAR => v.text(),
        KREIDE_NUMERIC | KREIDE_LOGICAL if v.numel() == 1 => v.text(),
        _ if is_short(&v.class(), v.numel()) => v.text(),
        _ => format!("{} {}", size_text(&v.dims()), v.class()),
    }
}
fn one_line(s: &str) -> String {
    let mut words = s.split_whitespace();
    let mut out = String::new();
    while let (true, Some(w)) = (out.len() < 80, words.next()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(w.chars().take(80));
    }
    out
}
