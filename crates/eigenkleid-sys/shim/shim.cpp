// Eigenkreide: C interface of Eigenkleid. No C++ exception leaves this file.
// SPDX-License-Identifier: MPL-2.0
#include "kreide.h"

#include "Eigenkleid.h"
#include "Eigenkleid/FirstStart.h"
#include "Eigenkleid/LibraryData.h"
#include "Eigenkleid/LibraryGraphics.h"
#include "Eigenkleid/LineEdit.h"
#include "Eigenkleid/Polygon.h"
#include "Eigenkleid/Settings.h"
#include "Eigenkleid/SmallBlocks.h"
#include "Eigenkleid/UiTable.h"

#include <filesystem>
#include <fstream>
#include <limits>
#include <map>
#include <mutex>
#include <unordered_map>

using Eigenkleid::Array;
using Eigenkleid::ClassId;
using Eigenkleid::internal::Polygons;
using Interp = Eigenkleid::Interpreter<>;

struct kreide_value {
  Array a;
};
struct kreide_object {
  Eigenkleid::internal::GraphicsPtr p;
};
struct kreide_history {
  Eigenkleid::History h;
};
struct kreide_first {
  Eigenkleid::FirstStart f;
};
// The lines of the user for the calls of input and keyboard that wait; the text is empty until it comes.
struct Lines {
  struct Line {
    bool ready = false, ended = false;
    std::string text;
  };
  std::mutex mutex;
  std::map<uint64_t, Line> waiting;
  uint64_t count = 0;
};
struct kreide_queue {
  std::shared_ptr<Eigenkleid::ui::Queue> p;
  std::shared_ptr<Lines> lines;
};
struct kreide_engine {
  Interp in;
  kreide_event_fn event;
  void* user;
  std::string failure, pasted;
  std::string prompt = Eigenkleid::promptText();
  std::shared_ptr<Lines> lines = std::make_shared<Lines>();
  int exitCode = 0;

  void emit(int kind, const std::string& s) { event(user, kind, s.data(), s.size()); }
};

namespace {
const double usualUnpackedBytes = Eigenkleid::maxUnpackedBytes();  // before the settings change it

size_t bytesOf(const Array& a) {
  size_t n = 64;
  if (a.is(ClassId::Cell)) {
    for (const Array& x : a.data<Array>()) n += bytesOf(x);
  } else if (a.is(ClassId::Struct)) {
    for (const Array& x : a.structData().values) n += bytesOf(x);
  } else {
    n += (a.isSparse() ? size_t(a.nnz()) * 2 : size_t(a.numel())) * (a.isComplex() ? 16 : 8);
  }
  return n;
}

template <typename R, typename F>
R guarded(R fallback, F&& f) noexcept {
  try {
    return f();
  } catch (...) {
    return fallback;
  }
}
void send(kreide_text_fn fn, void* user, const std::string& s) { fn(user, s.data(), s.size()); }

// Lists of texts cross the interface with this character between them.
constexpr char separator = '\x1f';
std::vector<std::string> split(const std::string& s) {
  std::vector<std::string> v;
  for (size_t at = 0, end;; at = end + 1) {
    end = s.find(separator, at);
    v.push_back(s.substr(at, end == std::string::npos ? end : end - at));
    if (end == std::string::npos) break;
  }
  return v;
}

// Each line of a request is a name, a separator and the value; names of lists come more than once.
std::string described(const Eigenkleid::ui::Request& r) {
  std::string s;
  auto put = [&](const char* name, const std::string& value) { s += name + (separator + value) + '\x1e'; };
  put("id", std::to_string(r.id));
  put("kind", std::to_string(int(r.kind)));
  put("figure", std::to_string(r.figure));
  put("title", r.title);
  put("text", r.text);
  put("icon", r.icon);
  put("path", r.path);
  put("multiple", r.multiple ? "1" : "0");
  put("ok", r.okLabel);
  put("cancel", r.cancelLabel);
  for (const auto& f : r.filters) put("filter", f.pattern + separator + f.name);
  for (const auto& x : r.items) put("item", x);
  for (const auto& x : r.defaults) put("default", x);
  for (const int x : r.lines) put("lines", std::to_string(x));
  for (const int x : r.selected) put("selected", std::to_string(x));
  return s;
}

struct Backend : Eigenkleid::ui::Backend {
  kreide_engine& e;
  explicit Backend(kreide_engine& e) : e(e) {}
  void refresh() override { e.emit(KREIDE_REFRESH, ""); }
  void request(const Eigenkleid::ui::Request& r) override { e.emit(KREIDE_REQUEST, described(r)); }
  void cancel(uint64_t id) override { e.emit(KREIDE_WITHDRAW, std::to_string(id)); }
};

// The line and the file of an error: the first file of the user, or else the function of the library that was called.
std::string placeOf(Interp& in, const Eigenkleid::Error& x) {
  return guarded(std::string(), [&]() -> std::string {
    if (x.identifier() == "Eigenkleid:syntax") {
      const std::string& m = x.message();
      const size_t end = m.find(".m: ");
      const std::string file = end == std::string::npos ? "" : m.substr(0, end + 2);
      std::error_code ec;
      const bool known = !file.empty() && std::filesystem::is_regular_file(file, ec);
      return std::to_string(x.loc().line) + "\n" + (known ? file : "");
    }
    const std::string lineOnly = x.loc().valid() ? std::to_string(x.loc().line) + "\n" : "";
    const Array stack = in.lastErrorStack();
    if (!stack.is(ClassId::Struct)) return lineOnly;
    const auto& s = stack.structData();
    const int file = s.find("file"), line = s.find("line");
    if (file < 0 || line < 0) return lineOnly;
    const std::string library = in.installFolder() + "/toolbox/";
    std::string called;
    for (size_t at = 0; at < s.values.size(); at += s.fields.size()) {
      const std::string name = s.values[at + size_t(file)].text();
      const int number = int(s.values[at + size_t(line)].elementAs<double>(0));
      if (name.empty()) continue;
      if (name.rfind(library, 0) != 0) return std::to_string(number) + "\n" + name;
      // The error is in code that the library function ran, such as the script of run.
      if (at == 0 && number != x.loc().line) return lineOnly;
      if (name != library + "matlab/lang/run.m") called = name;
    }
    return called.empty() ? lineOnly : lineOnly + called;
  });
}

// Reads a line for a program; callbacks run and Stop works during this time.
bool readLine(kreide_engine& e, const std::string& prompt, std::string& line) {
  struct Wait {
    kreide_engine& e;
    uint64_t number;
    explicit Wait(kreide_engine& e) : e(e) {
      const std::lock_guard<std::mutex> lock(e.lines->mutex);
      e.lines->waiting[number = ++e.lines->count];
    }
    ~Wait() {
      {
        const std::lock_guard<std::mutex> lock(e.lines->mutex);
        e.lines->waiting.erase(number);
      }
      e.emit(KREIDE_READ_END, std::to_string(number));
    }
  } wait(e);
  e.emit(KREIDE_REFRESH, "");
  // The host reads the variables of the base workspace.
  e.in.inWorkspace(true, [&] { e.emit(KREIDE_READ, std::to_string(wait.number) + "\n" + prompt); });
  Lines::Line answer;
  e.in.waitUntil(
      [&] {
        const std::lock_guard<std::mutex> lock(e.lines->mutex);
        answer = e.lines->waiting[wait.number];
        return answer.ready;
      },
      std::numeric_limits<double>::infinity());
  line = answer.text;
  return !answer.ended;
}

// Runs a part of a program, and reports its errors.
void report(kreide_engine& e, const std::string& text) {
  e.emit(KREIDE_ERROR, text);
  guarded(0, [&] {
    e.in.toDiary(text);
    return 0;
  });
}
template <typename F>
int ended(kreide_engine* e, F&& run) {
  try {
    run();
    return KREIDE_OK;
  } catch (const Eigenkleid::ExitRequest& x) {
    e->exitCode = x.code();
    return KREIDE_EXIT;
  } catch (const Eigenkleid::Error& x) {
    if (x.identifier() == "Eigenkleid:interrupted") return KREIDE_INTERRUPTED;
    report(*e, std::string("error: ") + x.what() + "\n");
    const std::string place = placeOf(e->in, x);
    if (!place.empty()) e->emit(KREIDE_PLACE, place);
  } catch (const std::exception& x) {
    report(*e, std::string("error: ") + x.what() + "\n");
  } catch (...) {
    e->emit(KREIDE_ERROR, "error: unknown error\n");
  }
  return KREIDE_FAILED;
}

using Eigenkleid::internal::GraphicsObject;
using Eigenkleid::internal::GraphicsPtr;
using Eigenkleid::internal::graphicsOf;

std::vector<double> numbers(const GraphicsObject& o, const char* name) {
  Array a;
  if (!o.property(name, a) || !Eigenkleid::isArithmeticClass(a.classId())) return {};
  std::vector<double> v(size_t(a.numel()));
  for (size_t k = 0; k < v.size(); ++k) v[k] = a.elementAs<double>(Eigen::Index(k));
  return v;
}

// The lines of the levels by marching squares: [level, x...; count, y...] for each line.
// The mean of the corners decides the ambiguous cells.
Array contourMatrix(const GraphicsObject& o) {
  Array za;
  if (!o.property("ZData", za)) return Array::zeros(ClassId::Double, {2, 0});
  const std::vector<double> x = numbers(o, "XData"), y = numbers(o, "YData"), z = numbers(o, "ZData");
  const size_t m = size_t(za.rows()), n = m ? z.size() / m : 0;
  std::vector<double> out;
  if (m < 2 || n < 2 || (x.size() != n && x.size() != m * n) || (y.size() != m && y.size() != m * n))
    return Array::zeros(ClassId::Double, {2, 0});
  auto px = [&](size_t i, size_t j) { return x.size() == m * n ? x[i + j * m] : x[j]; };
  auto py = [&](size_t i, size_t j) { return y.size() == m * n ? y[i + j * m] : y[i]; };
  // Grid edge 2 * k goes from node k to the next column, and edge 2 * k + 1 to the next row.
  auto point = [&](size_t e, double level) {
    const size_t k = e / 2, i = k % m, j = k / m, i2 = i + e % 2, j2 = j + 1 - e % 2;
    const double a = z[k], b = z[i2 + j2 * m], t = (level - a) / (b - a);
    return std::array<double, 2>{px(i, j) + t * (px(i2, j2) - px(i, j)), py(i, j) + t * (py(i2, j2) - py(i, j))};
  };
  constexpr size_t none = size_t(-1);
  for (const double level : numbers(o, "LevelList")) {
    std::unordered_map<size_t, std::array<size_t, 2>> next;
    std::vector<size_t> edges;
    auto join = [&](size_t a, size_t b) {
      for (int k = 0; k < 2; ++k, std::swap(a, b)) {
        auto r = next.try_emplace(a, std::array<size_t, 2>{b, none});
        if (r.second)
          edges.push_back(a);
        else
          r.first->second[1] = b;
      }
    };
    for (size_t j = 0; j + 1 < n; ++j)
      for (size_t i = 0; i + 1 < m; ++i) {
        const size_t k = i + j * m;
        const double c[4] = {z[k], z[k + 1], z[k + 1 + m], z[k + m]};
        const double sum = c[0] + c[1] + c[2] + c[3];
        if (!std::isfinite(sum)) continue;
        const size_t side[4] = {2 * k + 1, 2 * (k + 1), 2 * (k + m) + 1, 2 * k};
        size_t cut[4], count = 0;
        for (int s = 0; s < 4; ++s)
          if ((c[s] >= level) != (c[(s + 1) % 4] >= level)) cut[count++] = side[s];
        if (count == 2) join(cut[0], cut[1]);
        if (count == 4) {
          const bool joined = (sum / 4 >= level) == (c[0] >= level);
          join(cut[0], cut[joined ? 1 : 3]);
          join(cut[2], cut[joined ? 3 : 1]);
        }
      }
    std::unordered_map<size_t, bool> used;
    for (const bool open : {true, false})
      for (const size_t start : edges) {
        if (used[start] || (open && next[start][1] != none)) continue;
        std::vector<size_t> line;
        for (size_t e = start; e != none && !used[e];) {
          used[e] = true;
          line.push_back(e);
          const auto& t = next[e];
          e = t[0] != none && !used[t[0]] ? t[0] : t[1];
        }
        if (!open) line.push_back(start);
        out.insert(out.end(), {level, double(line.size())});
        for (const size_t e : line) {
          const auto p = point(e, level);
          out.insert(out.end(), p.begin(), p.end());
        }
      }
  }
  const Eigen::Index count = Eigen::Index(out.size() / 2);
  return Array::make(ClassId::Double, {2, count}, std::move(out));
}

// Brings the properties up to date that Eigenkleid does not calculate.
void prepare(GraphicsObject& o, const std::string& key) {
  if (o.deleted) return;
  if (o.type == "contour" && (key.empty() || key == "contourmatrix")) o.put("ContourMatrix", contourMatrix(o));
}

const char functions[] = R"M(
function varargout = contour(varargin), [varargout{1:nargout}] = kreide_contour('off', false, varargin); end
function varargout = contourf(varargin), [varargout{1:nargout}] = kreide_contour('on', false, varargin); end
function varargout = contour3(varargin), [varargout{1:nargout}] = kreide_contour('off', true, varargin); end
function varargout = kreide_contour(filled, high, a)
  h = el_contour(a, filled, high); if high, set(h, 'ZLocation', 'levels'); end
  if nargout > 0, varargout = {get(h, 'ContourMatrix'), h}; end
end
function varargout = clabel(varargin)
  k = 1; if nargin > 1 && isnumeric(varargin{1}), k = 2; end
  h = varargin{k}; el_check(el_ish(h, 'contour'), 'clabel', 'a contour object is needed'); set(h, 'ShowText', 'on'); if nargout > 0, varargout = {[]}; end
end
function varargout = colormap(varargin)
  a = varargin; t = []; if ~isempty(a) && el_ish(a{1}), t = a{1}; a(1) = []; end, if isempty(t), t = gca; end
  if isempty(a), varargout = {get(t, 'Colormap')}; return; end
  m = a{1};
  if ischar(m) || isstring(m), if strcmpi(m, 'default'), m = []; else, m = feval(char(m), 256); end
  else, el_check(ismatrix(m) && isreal(m) && size(m, 2) == 3 && all(m(:) >= 0 & m(:) <= 1), 'colormap', 'the map must have three columns with values from 0 to 1'); end
  set(t, 'Colormap', m); if nargout > 0, varargout = {get(t, 'Colormap')}; end
end
function saveas(h, file, format)
  if nargin > 2, file = kreide_extension(file, lower(char(format))); end
  kreide_file(h, file, 150, false);
end
function print(varargin)
  h = []; file = ''; format = ''; dpi = 150;
  for k = 1:nargin
    t = varargin{k};
    if ~(ischar(t) || isstring(t)), h = t; continue; end
    t = char(t);
    if strncmp(t, '-d', 2), format = t(3:end);
    elseif strncmp(t, '-r', 2), dpi = str2double(t(3:end)); el_check(dpi >= 0, 'print', 'the resolution is not valid'); if dpi == 0, dpi = 96; end
    elseif strncmp(t, '-f', 2) && ~isnan(str2double(t(3:end))), h = str2double(t(3:end));
    elseif any(strcmp(t, {'-vector', '-painters', '-image', '-opengl', '-bestfit', '-fillpage', '-loose', '-noui'}))
    elseif t(1) == '-', error('Eigenkreide:export', 'print: unknown option %s', t);
    else, file = t; end
  end
  if isempty(h), h = gcf; end, el_check(~isempty(file), 'print', 'a file name is needed; there is no printer');
  if ~isempty(format), file = kreide_extension(file, format); end
  kreide_file(h, file, dpi, false);
end
function exportgraphics(h, file, varargin)
  dpi = 150; el_check(mod(numel(varargin), 2) == 0, 'exportgraphics', 'names and values are needed');
  for k = 1:2:numel(varargin)
    switch lower(char(varargin{k}))
      case 'resolution', dpi = double(varargin{k+1});
      case 'contenttype'
      otherwise, error('Eigenkreide:export', 'exportgraphics: the option %s is not available', char(varargin{k}));
    end
  end
  kreide_file(h, file, dpi, true);
end
function file = kreide_extension(file, format)
  switch format
    case {'png', 'pdf', 'svg'}, e = ['.' format];
    case {'jpg', 'jpeg'}, e = '.jpg';
    otherwise, error('Eigenkreide:export', 'The format %s is not available; use png, jpg, svg or pdf', format);
  end
  file = char(file); [~, ~, old] = fileparts(file); if isempty(old) || ~any(strcmpi(old, {'.png', '.pdf', '.svg', '.jpg', '.jpeg'})), file = [file e]; end
end
function kreide_file(h, file, dpi, crop)
  if isnumeric(h), h = figure(h); end, file = char(file); if isempty(file) || file(1) ~= '/', file = fullfile(pwd, file); end
  f = ancestor(h, 'figure'); el_check(isscalar(h) && ~isempty(f), 'export', 'a figure or axes is needed'); a = []; if ~isequal(h, f), a = ancestor(h, 'axes'); end
  kreide_export(f, a, dpi, crop, file);
end
)M";
}  // namespace

kreide_engine* kreide_new(kreide_event_fn on_event, void* user) {
  return guarded<kreide_engine*>(nullptr, [&] {
    auto e = std::make_unique<kreide_engine>();
    kreide_engine* p = e.get();
    p->event = on_event;
    p->user = user;
    p->in.setOutput([p](const std::string& s, bool error) {
      p->emit(error ? KREIDE_ERROR : KREIDE_OUTPUT, s);
    });
    p->in.setUiBackend(std::make_shared<Backend>(*p));
    p->in.setLineReader([p](const std::string& prompt, std::string& line) { return readLine(*p, prompt, line); });
    p->in.setClipboard([p](bool copy, std::string& text) {
      p->failure.clear();
      p->pasted.clear();
      p->emit(copy ? KREIDE_COPY : KREIDE_PASTE, text);
      if (!p->failure.empty()) throw Eigenkleid::Error(p->failure, {}, "Eigenkreide:clipboard");
      if (!copy) text = p->pasted;
    });
    p->in.addFunction("clc", [p](Interp&, std::vector<Array>&, int) -> std::vector<Array> {
      p->emit(KREIDE_CLEAR, "");
      return {};
    });
    // The interpreter clears the workspace when the request leaves eval, so the host saves it here.
    for (const char* name : {"exit", "quit"}) {
      const Interp::Builtin leave = *p->in.findBuiltin(name);
      p->in.addFunction(name, [p, leave](Interp& in, std::vector<Array>& a, int nargout) -> std::vector<Array> {
        try {
          return leave(in, a, nargout);
        } catch (const Eigenkleid::ExitRequest&) {
          in.inWorkspace(true, [p] { p->emit(KREIDE_LEAVE, ""); });
          throw;
        }
      });
    }
#ifdef EIGENKLEID_WITH_HDF5
    // The installed HDF5 is often not safe for threads, and the workers of a pool are threads.
    const Interp::Builtin load = *p->in.findBuiltin("load");
    p->in.addFunction("load", [load](Interp& in, std::vector<Array>& a, int nargout) -> std::vector<Array> {
      static std::mutex mutex;
      const std::lock_guard<std::mutex> lock(mutex);
      return load(in, a, nargout);
    });
#endif
    // The window sends keys while a pause without a time waits.
    const Interp::Builtin pause = *p->in.findBuiltin("pause");
    p->in.addFunction("pause", [p, pause](Interp& in, std::vector<Array>& a, int nargout) -> std::vector<Array> {
      if (!a.empty()) return pause(in, a, nargout);
      struct Mark {
        kreide_engine& e;
        explicit Mark(kreide_engine& e) : e(e) { e.emit(KREIDE_PAUSE, "1"); }
        ~Mark() { e.emit(KREIDE_PAUSE, "0"); }
      } mark(*p);
      return pause(in, a, nargout);
    });
    const Interp::Builtin get = *p->in.findBuiltin("get");
    p->in.addFunction("get", [get](Interp& in, std::vector<Array>& a, int nargout) -> std::vector<Array> {
      const GraphicsPtr o = a.empty() ? nullptr : graphicsOf(a[0]);
      if (!o) return get(in, a, nargout);
      const bool named = a.size() > 1 && (a[1].is(ClassId::Char) || a[1].is(ClassId::String));
      const std::string key = named ? Eigenkleid::internal::graphicsKey(a[1].text()) : "";
      for (Eigen::Index k = 0; k < a[0].numel(); ++k)
        if (const GraphicsPtr x = graphicsOf(a[0], size_t(k))) prepare(*x, key);
      std::vector<Array> r = get(in, a, nargout);
      if (key == "colormap" && a[0].numel() == 1 && !r.empty() && r[0].isEmpty()) {
        const GraphicsPtr f = o->above("figure");
        if (f && f != o) f->property("Colormap", r[0]);
        if (r[0].isEmpty()) r[0] = in.call("parula", {Array::scalar(256)}, 1).at(0);
      }
      return r;
    });
    p->in.addFunction("kreide_export", [p](Interp&, std::vector<Array>& a, int) -> std::vector<Array> {
      const GraphicsPtr f = graphicsOf(a.at(0)), ax = graphicsOf(a.at(1));
      p->failure.clear();
      p->emit(KREIDE_EXPORT, std::to_string(f->id) + "\n" + std::to_string(ax ? ax->id : 0) + "\n" +
                              std::to_string(a.at(2).elementAs<double>(0)) + "\n" +
                              std::to_string(int(a.at(3).elementAs<double>(0))) + "\n" + a.at(4).text());
      if (!p->failure.empty()) throw Eigenkleid::Error(p->failure, {}, "Eigenkreide:export");
      return {};
    });
    p->in.addScriptFunctions(functions);
    return e.release();
  });
}
void kreide_free(kreide_engine* e) { delete e; }

int kreide_eval(kreide_engine* e, const char* code, size_t length) {
  return ended(e, [&] {
    const std::string text(code, length);
    if (e->in.diaryIsOn()) e->in.toDiary(e->prompt + " " + text + "\n");
    e->in.eval(text);
  });
}

int kreide_exit_code(const kreide_engine* e) { return e->exitCode; }

int kreide_save(kreide_engine* e, const char* path, size_t most, kreide_text_fn skipped, void* user) {
  using Mat = Eigenkleid::internal::MatFile<Eigenkleid::DefaultConfig>;
  return guarded<int>(KREIDE_FAILED, [&]() -> int {
    typename Mat::Vars vars;
    size_t bytes = 0;
    for (const std::string& n : e->in.varNames()) {
      vars.emplace_back(n, e->in.var(n));
      bytes += bytesOf(vars.back().second);
    }
    if (most && bytes > most) return KREIDE_LARGE;
    const auto writable = [&](const Eigenkleid::Array& a) {
      try {
        return Mat::writable(e->in, a);
      } catch (const Eigenkleid::Error&) {  // from a saveobj method
        return false;
      }
    };
    typename Mat::Vars good;
    for (auto& v : vars) {
      if (writable(v.second))
        good.push_back(std::move(v));
      else
        send(skipped, user, v.first + " (" + v.second.className() + ")");
    }
    const std::string data = Mat::write(e->in, good);
    // A new file takes the place of the old one only when it is complete.
    const std::string part = std::string(path) + ".part";
    {
      std::ofstream f(part, std::ios::binary);
      f.write(data.data(), std::streamsize(data.size()));
      f.close();
      if (!f) return KREIDE_FAILED;
    }
    std::filesystem::rename(part, path);
    return KREIDE_OK;
  });
}

int kreide_load(kreide_engine* e, const char* path) {
  std::string why = "unknown error";
  try {
    std::ifstream f(path, std::ios::binary);
    std::stringstream s;
    s << f.rdbuf();
    if (!f) throw std::runtime_error("the file cannot be read");
    for (auto& v : Eigenkleid::internal::MatFile<Eigenkleid::DefaultConfig>::read(e->in, s.str()))
      e->in.setVar(v.first, v.second);
    return KREIDE_OK;
  } catch (const std::exception& x) {
    why = x.what();
  } catch (...) {
  }
  e->emit(KREIDE_ERROR, "The variables of the last session were not restored: " + why + "\n");
  return KREIDE_FAILED;
}

int kreide_check(const char* code, size_t length) {
  return guarded<int>(KREIDE_FAILED, [&] {
    const std::string text(code, length);
    if (Eigenkleid::isIncomplete(text)) return KREIDE_INCOMPLETE;
    Eigenkleid::syntax::ParseOptions opt;
    opt.lex.commandSyntax = Eigenkleid::syntax::CommandSyntax::Auto;
    Eigenkleid::syntax::Parser(opt).parseProgram(text);
    return KREIDE_OK;
  });
}

void kreide_interrupt(kreide_engine* e) { e->in.requestInterrupt(); }
void kreide_interrupt_cleanup(kreide_engine* e) { e->in.interruptCleanups(); }

double kreide_timer_seconds(const kreide_engine* e) {
  return guarded(std::numeric_limits<double>::infinity(), [&] { return e->in.secondsToTimer(); });
}
int kreide_small_blocks(void) { return Eigenkleid::smallBlocksActive(); }

int kreide_idle(kreide_engine* e) {
  return ended(e, [&] { e->in.runEvents(); });
}

kreide_queue* kreide_events(kreide_engine* e) {
  return guarded<kreide_queue*>(nullptr, [&] { return new kreide_queue{e->in.uiQueue(), e->lines}; });
}
void kreide_events_free(kreide_queue* q) { delete q; }
size_t kreide_events_waiting(const kreide_queue* q) { return q->p->size(); }
uint64_t kreide_events_done(const kreide_queue* q) { return q->p->done(); }

void kreide_answer(kreide_queue* q, uint64_t number, const char* text, size_t length) {
  guarded(0, [&] {
    Lines::Line line{true, !text, text ? std::string(text, length) : std::string()};
    const std::lock_guard<std::mutex> lock(q->lines->mutex);
    const auto at = q->lines->waiting.find(number);
    if (at != q->lines->waiting.end()) at->second = std::move(line);
    return 0;
  });
}

uint64_t kreide_post(kreide_queue* q, const kreide_input* i) {
  return guarded<uint64_t>(0, [&] {
    Eigenkleid::ui::Event e;
    e.kind = Eigenkleid::ui::Event::Kind(i->kind);
    e.object = i->object;
    const std::string text(i->text, i->length);
    const std::vector<double> v(i->values, i->values + i->count);
    if (e.kind == Eigenkleid::ui::Event::Kind::Reply) {
      e.request = i->object;
      e.cancelled = i->cancelled;
      e.indices.assign(v.begin(), v.end());
      if (i->texts) e.texts = split(text);
    } else if (i->texts) {
      e.value = Array::chars(text);
    } else {
      const Eigen::Index rows = Eigen::Index(i->rows ? i->rows : 1);
      e.value = Array::make(ClassId::Double, {rows, Eigen::Index(v.size()) / rows}, std::vector<double>(v));
    }
    if (e.kind == Eigenkleid::ui::Event::Kind::Edited) e.indices = {i->cell[0], i->cell[1]};
    e.x = i->x;
    e.y = i->y;
    e.button = i->button;
    e.doubleClick = i->twice;
    if (i->placed) e.data = {i->data[0], i->data[1], 0};
    e.amount = i->amount;
    e.character = i->character;
    e.key = i->key;
    const char* const names[] = {"shift", "control", "alt", "command"};
    for (int k = 0; k < 4; ++k)
      if (i->modifiers >> k & 1) e.modifiers.push_back(names[k]);
    if (e.kind == Eigenkleid::ui::Event::Kind::Resize) {
      e.position[2] = i->x;
      e.position[3] = i->y;
    }
    return q->p->post(std::move(e));
  });
}

void kreide_folder(kreide_engine* e, const char* path) {
  guarded(0, [&] {
    std::filesystem::current_path(path);
    e->in.setFolder(path);
    return 0;
  });
}

void kreide_install_folder(kreide_engine* e, const char* path) {
  guarded(0, [&] {
    e->in.setInstallFolder(path);
    return 0;
  });
}

void kreide_names(kreide_engine* e, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    for (const std::string& n : e->in.varNames()) send(fn, user, n);
    return 0;
  });
}
size_t kreide_complete(kreide_engine* e, const char* text, size_t length, kreide_text_fn fn, void* user) {
  return guarded(length, [&] {
    const Eigenkleid::Completion c = Eigenkleid::complete(e->in, std::string(text, length), length);
    send(fn, user, c.prefix);
    for (const Eigenkleid::Candidate& x : c.candidates) {
      send(fn, user, x.text);
      send(fn, user, x.kindName());
    }
    return c.start;
  });
}

void kreide_rehash(kreide_engine* e) { e->in.rehash(); }

void kreide_path(kreide_engine* e, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    for (const std::string& p : e->in.path()) send(fn, user, p);
    return 0;
  });
}

kreide_history* kreide_history_open(const char* file, size_t limit) {
  return guarded<kreide_history*>(nullptr, [&] {
    return new kreide_history{Eigenkleid::History(file ? file : Eigenkleid::History::defaultFile(), limit)};
  });
}
void kreide_history_free(kreide_history* h) { delete h; }

void kreide_old_variables(kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    for (const std::string& w : Eigenkleid::Settings::oldVariables()) send(fn, user, w);
    return 0;
  });
}
void kreide_user_folder(kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    send(fn, user, Eigenkleid::userFolder());
    return 0;
  });
}
void kreide_default_workbench(kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    send(fn, user, Eigenkleid::Settings::read().workbench);
    return 0;
  });
}

kreide_first* kreide_first_look(void) {
  return guarded((kreide_first*)nullptr, [] { return new kreide_first{Eigenkleid::FirstStart::look()}; });
}
void kreide_first_free(kreide_first* f) { delete f; }
void kreide_first_get(kreide_first* p, const char* name, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    const Eigenkleid::FirstStart& f = p->f;
    const std::string key = name;
    const auto flag = [&](const char* k, bool on) {
      if (key == k) send(fn, user, on ? "1" : "0");
    };
    if (key == "config") send(fn, user, f.config);
    if (key == "workbench") send(fn, user, f.workbench);
    if (key == "old_folder" && !f.oldFolder.empty()) send(fn, user, f.oldFolder);
    if (key == "octave_history") send(fn, user, f.octaveHistory);
    if (key == "octave_start") send(fn, user, f.octaveStart);
    if (key == "octave_folders")
      for (const std::string& t : f.octaveFolders) send(fn, user, t);
    flag("makes_config", f.makesConfig);
    flag("makes_workbench", f.makesWorkbench);
    flag("start_runs", f.startRuns);
    flag("copy_history", f.copyHistory);
    flag("use_folders", f.useFolders);
    flag("run_start", f.runStart);
    return 0;
  });
}
void kreide_first_turn(kreide_first* p, const char* name, int on) {
  guarded(0, [&] {
    const std::string key = name;
    if (key == "copy_history") p->f.copyHistory = on;
    if (key == "use_folders") p->f.useFolders = on;
    if (key == "run_start") p->f.runStart = on;
    return 0;
  });
}
static void sendError(kreide_text_fn fn, void* user, const std::function<std::string()>& f) {
  std::string error = "The files cannot be created";
  try {
    error = f();
  } catch (const std::exception& e) {
    error += std::string(": ") + e.what();
  } catch (...) {
  }
  if (!error.empty()) send(fn, user, error);
}
void kreide_first_select(kreide_first* p, const char* folder, kreide_text_fn fn, void* user) {
  sendError(fn, user, [&] { return p->f.select(folder); });
}
void kreide_first_create(kreide_first* p, kreide_text_fn fn, void* user) {
  sendError(fn, user, [&] { return p->f.create(); });
}

void kreide_settings_file(kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    send(fn, user, Eigenkleid::Settings::defaultFile());
    return 0;
  });
}
void kreide_settings_get(const char* file, const char* key, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    for (const std::string& v : Eigenkleid::Settings::values(key, file))
      if (Eigenkleid::Settings::check(key, v).empty()) send(fn, user, v);
    return 0;
  });
}
void kreide_settings_set(const char* file, const char* key, const char* const* values, size_t count, kreide_text_fn fn,
                      void* user) {
  std::string error = "The settings are not saved";
  try {
    error = Eigenkleid::Settings::set(key, std::vector<std::string>(values, values + count), file);
  } catch (const std::exception& e) {
    error += std::string(": ") + e.what();
  } catch (...) {
  }
  if (!error.empty()) send(fn, user, error);
}
void kreide_settings_start(kreide_engine* e, const char* file, kreide_text_fn startup, void* user) {
  ended(e, [&] {
    const Eigenkleid::Settings s = Eigenkleid::Settings::read(file);
    for (const std::string& w : s.warnings) e->emit(KREIDE_ERROR, "warning: " + w + "\n");
    s.apply(e->in);
    if (!s.prompt.empty()) e->prompt = s.prompt;
    if (!s.startup.empty()) send(startup, user, s.startup);
  });
}
void kreide_settings_apply(kreide_engine* e, const char* file, const char* name) {
  ended(e, [&] {
    const Eigenkleid::Settings s = Eigenkleid::Settings::read(file);
    const std::string key = name;
    if (key == "format") e->in.setFormatLong(s.format == "long");
    if (key == "workers") Eigenkleid::setDefaultWorkers(s.workers);
    if (key == "max_elements") Eigenkleid::setMaxElements(s.maxElements > 0 ? s.maxElements : double(EIGENKLEID_MAXMATRIX));
    if (key == "max_unpacked_bytes")
      Eigenkleid::setMaxUnpackedBytes(s.maxUnpackedBytes > 0 ? s.maxUnpackedBytes : usualUnpackedBytes);
    if (key == "path")
      for (const std::string& p : s.path) e->in.addStartPath(p, true);
  });
}
void kreide_history_read(kreide_history* h, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    for (const std::string& x : h->h.read()) send(fn, user, x);
    return 0;
  });
}
void kreide_history_add(kreide_history* h, const char* text, size_t length) {
  guarded(0, [&] {
    h->h.add(std::string(text, length));
    return 0;
  });
}
kreide_value* kreide_get(kreide_engine* e, const char* name) {
  return guarded<kreide_value*>(nullptr, [&] { return e->in.hasVar(name) ? new kreide_value{e->in.var(name)} : nullptr; });
}

kreide_value* kreide_call(kreide_engine* e, const char* function, double argument) {
  return guarded<kreide_value*>(nullptr, [&] { return new kreide_value{e->in.call(function, {Array::scalar(argument)}, 1).at(0)}; });
}

void kreide_value_free(kreide_value* v) { delete v; }
int kreide_value_kind(const kreide_value* v) {
  const ClassId c = v->a.classId();
  if (c == ClassId::Char) return KREIDE_CHAR;
  if (c == ClassId::Cell) return KREIDE_CELL;
  if (c == ClassId::Logical) return KREIDE_LOGICAL;
  return Eigenkleid::isArithmeticClass(c) ? KREIDE_NUMERIC : KREIDE_OTHER;
}
int kreide_value_complex(const kreide_value* v) { return v->a.isComplex(); }
int kreide_value_sparse(const kreide_value* v) { return v->a.isSparse(); }
size_t kreide_value_numel(const kreide_value* v) { return size_t(v->a.numel()); }
size_t kreide_value_dims(const kreide_value* v, size_t* dims, size_t capacity) {
  const auto& d = v->a.dims();
  for (size_t k = 0; k < std::min(capacity, size_t(d.size())); ++k) dims[k] = size_t(d[k]);
  return d.size();
}
const void* kreide_value_data(const kreide_value* v) {
  if (!Eigenkleid::isArithmeticClass(v->a.classId()) || v->a.isSparse()) return nullptr;
  return guarded<const void*>(nullptr, [&] {
    return v->a.visitArithmetic([&](auto tag) -> const void* { return v->a.data<decltype(tag)>().data(); });
  });
}
size_t kreide_value_read(const kreide_value* v, size_t first, size_t count, double* re, double* im) {
  const Array& a = v->a;
  if (!Eigenkleid::isArithmeticClass(a.classId())) return 0;
  return guarded<size_t>(0, [&] {
    const size_t n = size_t(a.numel()), last = first < n ? first + std::min(count, n - first) : first;
    for (size_t k = first; k < last; ++k) {
      if (im) {
        const auto z = a.elementAs<std::complex<double>>(Eigen::Index(k));
        re[k - first] = z.real();
        im[k - first] = z.imag();
      } else {
        re[k - first] = a.elementAs<double>(Eigen::Index(k));
      }
    }
    return last - first;
  });
}
void kreide_value_class(const kreide_value* v, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    send(fn, user, v->a.className());
    return 0;
  });
}
void kreide_value_text(const kreide_value* v, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    const bool text = (v->a.is(ClassId::Char) || v->a.is(ClassId::String)) && (v->a.numel() == 1 || v->a.rows() == 1);
    send(fn, user, text ? v->a.text() : v->a.is(ClassId::Char) && v->a.isEmpty() ? "" : Eigenkleid::internal::dispText(v->a, {}));
    return 0;
  });
}
kreide_value* kreide_value_cell(const kreide_value* v, size_t k) {
  if (!v->a.is(ClassId::Cell) || k >= size_t(v->a.numel())) return nullptr;
  return guarded<kreide_value*>(nullptr, [&] { return new kreide_value{v->a.data<Array>()[k]}; });
}

kreide_object* kreide_root(kreide_engine* e) {
  return guarded<kreide_object*>(nullptr, [&]() -> kreide_object* {
    auto p = Eigenkleid::internal::graphicsOf(e->in.call("groot", {}, 1).at(0));
    return p ? new kreide_object{p} : nullptr;
  });
}
void kreide_object_free(kreide_object* o) { delete o; }
// The places of the values are those in the list "names" of the function yyaxis.
static const Array* sideValue(const GraphicsObject& o, size_t which) {
  const auto s = o.data.find("YSides");
  if (o.side < 1 || o.side > 2 || s == o.data.end() || !s->second.is(ClassId::Cell)) return nullptr;
  const auto& sides = s->second.data<Array>();
  if (sides.size() != 2 || !sides[size_t(2 - o.side)].is(ClassId::Cell)) return nullptr;
  const auto& values = sides[size_t(2 - o.side)].data<Array>();
  return which < values.size() ? &values[which] : nullptr;
}
size_t kreide_ticks(const double limits[2], int log, double parts, double* out, size_t count) {
  return guarded<size_t>(0, [&] {
    const std::vector<double> v = Eigenkleid::ui::axisTicks(limits[0], limits[1], log != 0, parts);
    const size_t n = std::min(count, v.size());
    std::copy_n(v.begin(), n, out);
    return n;
  });
}
kreide_value* kreide_triangles(const double* points, size_t count) {
  return guarded<kreide_value*>(nullptr, [&] {
    std::vector<Polygons::Loop> loops(1);
    for (size_t k = 0; k < count; ++k) {
      const double x = points[2 * k], y = points[2 * k + 1];
      if (std::isfinite(x) && std::isfinite(y))
        loops.back().push_back({x, y});
      else if (!loops.back().empty())
        loops.emplace_back();
    }
    const Polygons region = Eigenkleid::internal::simplified(loops, true);
    std::vector<Polygons::Point> all;
    for (const Polygons::Loop& l : region.loops) all.insert(all.end(), l.begin(), l.end());
    const auto triangles = Eigenkleid::internal::triangulated(region);
    std::vector<double> v;
    for (const auto& t : triangles)
      for (size_t k = 0; k < 6; ++k) v.push_back(all[size_t(t[k / 2])][k % 2]);
    const Eigen::Index n = Eigen::Index(triangles.size());
    return new kreide_value{Array::make(ClassId::Double, {6, n}, std::move(v))};
  });
}
int kreide_object_side(const kreide_object* o) { return o->p->side; }
kreide_value* kreide_side_value(const kreide_object* o, size_t which) {
  return guarded<kreide_value*>(nullptr, [&]() -> kreide_value* {
    const Array* a = sideValue(*o->p, which);
    return a ? new kreide_value{*a} : nullptr;
  });
}
int kreide_side_limits(const kreide_object* o, double limits[2]) {
  return guarded(0, [&] {
    GraphicsObject& x = *o->p;
    const Array *mode = sideValue(x, 12), *scale = sideValue(x, 4), *kept = sideValue(x, 0);
    if (!mode || !scale || !kept) return 0;
    if (mode->text() == "manual") {
      for (int k = 0; k < 2; ++k) limits[k] = kept->elementAs<double>(k);
      return 1;
    }
    // The limits follow the data, so they are calculated with the other side as the active one.
    struct Restore {
      GraphicsObject& x;
      int side = x.side;
      Array mode = x.props.at("ylimmode").value, scale = x.props.at("yscale").value;
      ~Restore() {
        x.side = side;
        x.props.at("ylimmode").value = mode;
        x.props.at("yscale").value = scale;
      }
    } restore{x};
    x.side = 3 - x.side;
    x.props.at("ylimmode").value = *mode;
    x.props.at("yscale").value = *scale;
    Array out;
    if (x.property("YLim", out) && out.numel() == 2)
      for (int k = 0; k < 2; ++k) limits[k] = out.elementAs<double>(k);
    return 0;
  });
}
uint64_t kreide_object_id(const kreide_object* o) { return o->p->id; }
int kreide_object_view(const kreide_object* o, kreide_view* v) {
  return guarded(0, [&] {
    const Eigenkleid::ui::View w = Eigenkleid::ui::view(*o->p);
    const Eigenkleid::ui::Rect r = Eigenkleid::ui::rectInFigure(*o->p);
    *v = {int(w.kind),
          w.on,
          w.visible,
          w.enabled,
          w.editable,
          w.multiline,
          w.multiple,
          w.transparent,
          w.border,
          w.open,
          w.align == "left" ? 0 : w.align == "right" ? 2 : 1,
          w.value,
          w.minimum,
          w.maximum,
          {w.smallStep, w.largeStep},
          w.fontPixels,
          {w.color[0], w.color[1], w.color[2]},
          {w.background[0], w.background[1], w.background[2]},
          {r.x, r.y, r.width, r.height}};
    return 1;
  });
}
void kreide_object_words(const kreide_object* o, int which, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    const Eigenkleid::ui::View w = Eigenkleid::ui::view(*o->p);
    if (which == KREIDE_TEXT) send(fn, user, w.text);
    if (which == KREIDE_TIP) send(fn, user, w.tooltip);
    if (which == KREIDE_ITEMS)
      for (const std::string& s : w.items) send(fn, user, s);
    if (which == KREIDE_SELECTED)
      for (const int k : w.selected) send(fn, user, std::to_string(k));
    return 0;
  });
}
uint64_t kreide_object_revision(const kreide_object* o) { return o->p->revision; }
int kreide_object_scroll(const kreide_object* o, kreide_scroll* s) {
  return guarded(0, [&] {
    const Eigenkleid::ui::Scrolling w = Eigenkleid::ui::scrolling(*o->p);
    const Eigenkleid::ui::Rect c = Eigenkleid::ui::contents(*o->p);
    Eigenkleid::ui::Rect r;
    if (o->p->type != "figure") r = Eigenkleid::ui::rectInFigure(*o->p);
    *s = {{r.x + c.x, r.y + c.y, c.width, c.height}, {w.area.x, w.area.y, w.area.width, w.area.height}, {w.x, w.y}};
    return int(w.on);
  });
}
void kreide_object_table(const kreide_object* o, size_t most, kreide_text_fn fn, void* user) {
  guarded(0, [&] {
    const Eigenkleid::ui::TableView t(*o->p);
    using Kind = Eigenkleid::ui::TableColumn::Kind;
    auto put = [&](char name, const std::string& value) { send(fn, user, name + value); };
    put('r', std::to_string(t.rows));
    put('f', std::string(t.namedColumns ? "1" : "0") + (t.multiple ? "1" : "0") + (t.striped ? "1" : "0"));
    put('m', t.selectionType);
    for (const auto& s : t.stripes)
      put('s', std::to_string(s[0]) + separator + std::to_string(s[1]) + separator + std::to_string(s[2]));
    for (const auto& c : t.columns) {
      std::string s = std::to_string(int(c.kind)) + separator + (c.editable ? "1" : "0") + separator +
                      std::to_string(c.width) + separator + std::to_string(c.weight) + separator + c.name;
      for (const std::string& x : c.choices) s += separator + x;
      put('c', s);
    }
    for (const auto& c : t.chosen) put('x', std::to_string(c.first) + separator + std::to_string(c.second));
    const size_t columns = std::max<size_t>(t.columns.size(), 1);
    const int rows = int(std::min(size_t(std::max(t.rows, 0)), most / columns));
    for (size_t k = 0; k < std::min(t.rowNames.size(), size_t(rows)); ++k) put('n', t.rowNames[k]);
    for (int r = 1; r <= rows; ++r)
      for (int c = 1; c <= int(t.columns.size()); ++c)
        put('t', t.columns[size_t(c - 1)].kind == Kind::Check ? (t.on(r, c) ? "1" : "0") : t.text(r, c));
    return 0;
  });
}
int kreide_object_number(const kreide_object* o) { return o->p->number; }
void kreide_object_type(const kreide_object* o, kreide_text_fn fn, void* user) { send(fn, user, o->p->type); }
size_t kreide_object_children(const kreide_object* o) { return o->p->kids.size(); }
kreide_object* kreide_object_child(const kreide_object* o, size_t k) {
  const auto& kids = o->p->kids;
  if (k >= kids.size()) return nullptr;
  return guarded<kreide_object*>(nullptr, [&] { return new kreide_object{kids[kids.size() - 1 - k]}; });
}
kreide_value* kreide_object_get(const kreide_object* o, const char* property) {
  return guarded<kreide_value*>(nullptr, [&]() -> kreide_value* {
    Array out;
    prepare(*o->p, Eigenkleid::internal::graphicsKey(property));
    return o->p->property(property, out) ? new kreide_value{out} : nullptr;
  });
}
kreide_object* kreide_value_object(const kreide_value* v) {
  return guarded<kreide_object*>(nullptr, [&]() -> kreide_object* {
    auto p = Eigenkleid::internal::graphicsOf(v->a);
    return p ? new kreide_object{p} : nullptr;
  });
}
void kreide_object_set(kreide_object* o, const char* property, const double* v, size_t n) {
  guarded(0, [&] {
    o->p->assign(property, Array::make(ClassId::Double, {1, Eigen::Index(n)}, std::vector<double>(v, v + n)));
    return 0;
  });
}
void kreide_object_set_text(kreide_object* o, const char* property, const char* text) {
  guarded(0, [&] {
    o->p->assign(property, Array::chars(text));
    return 0;
  });
}
void kreide_fail(kreide_engine* e, const char* text, size_t length) { e->failure.assign(text, length); }
void kreide_paste(kreide_engine* e, const char* text, size_t length) { e->pasted.assign(text, length); }
