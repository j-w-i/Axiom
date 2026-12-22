import 'dart:typed_data';

/// What a part of a line of code is.
enum Part { comment, string, keyword, number, type, call }

/// A string of a language: what opens it, what closes it, whether `\` keeps the next character
/// from closing it, and whether it goes on over the end of a line.
class Quoted {
  const Quoted(this.open, {String? close, this.escapes = true, this.lines = false})
    : close = close ?? open;
  final String open, close;
  final bool escapes, lines;
}

/// How a language is written, as far as colours need it: no grammar, one pass over each line, and
/// what a line leaves open is carried to the next.
class Language {
  const Language(
    this.name, {
    this.line = const ['//'],
    this.block = ('/*', '*/'),
    this.nests = false,
    this.quoted = _usual,
    this.words = const {},
    this.anyCase = false,
    this.types = true,
    this.inWord = '',
    this.keys = false,
    this.tags = false,
  });
  final String name;

  /// What begins a comment up to the end of the line, and one that has an end of its own.
  final List<String> line;
  final (String, String)? block;
  final bool nests;

  /// The longer openers first.
  final List<Quoted> quoted;
  final Set<String> words;

  /// Keywords are the same in capitals, as in SQL.
  final bool anyCase;

  /// A name that begins with a capital is a type.
  final bool types;

  /// What belongs to a word beside letters, digits and `_`.
  final String inWord;

  /// A word before `:` or `=` is a name of its own, as in YAML and TOML.
  final bool keys;

  /// `<name` and `</name` are tags.
  final bool tags;
}

const _usual = [Quoted('"'), Quoted("'")];
const _js = [Quoted('"'), Quoted("'"), Quoted('`', lines: true)];

Set<String> _w(String s) => s.split(' ').toSet();

final _javascript = _w(
  'abstract any as async await boolean break case catch class const continue debugger declare '
  'default delete do else enum export extends false finally for from function get if implements '
  'import in infer instanceof interface is keyof let namespace never new null number object of '
  'private protected public readonly return satisfies set static string super switch symbol this '
  'throw true try type typeof undefined unknown using var void while with yield',
);
final _c = _w(
  'alignas alignof auto bool break case catch char class concept const consteval constexpr '
  'constinit continue co_await co_return co_yield decltype default delete do double else enum '
  'explicit export extern false final float for friend goto if inline int long mutable namespace '
  'new noexcept nullptr operator override private protected public register requires return short '
  'signed sizeof static static_assert struct switch template this thread_local throw true try '
  'typedef typeid typename union unsigned using virtual void volatile while NULL',
);
final _shell = _w(
  'case do done elif else esac exit export fi for function if in local readonly return select set '
  'shift source then trap unset until while',
);

final List<Language> _all = [
  Language(
    'rust',
    nests: true,
    // A lifetime is no string: only `'x'` and `'\n'` are, and those the scanner knows.
    quoted: const [
      Quoted('r##"', close: '"##', escapes: false, lines: true),
      Quoted('r#"', close: '"#', escapes: false, lines: true),
      Quoted('r"', close: '"', escapes: false, lines: true),
      Quoted('b"', close: '"', lines: true),
      Quoted('"', lines: true),
    ],
    words: _w(
      'as async await break const continue crate dyn else enum extern false fn for if impl in let '
      'loop match mod move mut pub ref return self static struct super trait true type unsafe use '
      'where while yield bool char str u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize f32 f64',
    ),
  ),
  Language(
    'dart',
    quoted: const [
      Quoted("r'''", close: "'''", escapes: false, lines: true),
      Quoted('r"""', close: '"""', escapes: false, lines: true),
      Quoted("'''", lines: true),
      Quoted('"""', lines: true),
      Quoted("r'", close: "'", escapes: false),
      Quoted('r"', close: '"', escapes: false),
      ..._usual,
    ],
    words: _w(
      'abstract as assert async await base bool break case catch class const continue covariant '
      'default deferred do double dynamic else enum export extends extension external factory '
      'false final finally for get hide if implements import in int interface is late library '
      'mixin new null num on operator part required rethrow return sealed set show static super '
      'switch sync this throw true try typedef var void when while with yield',
    ),
  ),
  Language('typescript', quoted: _js, words: _javascript),
  Language(
    'python',
    line: const ['#'],
    block: null,
    quoted: const [
      Quoted('"""', lines: true),
      Quoted("'''", lines: true),
      Quoted('r"', close: '"', escapes: false),
      Quoted("r'", close: "'", escapes: false),
      ..._usual,
    ],
    words: _w(
      'and as assert async await break case class continue def del elif else except False finally '
      'for from global if import in is lambda match None nonlocal not or pass raise return self '
      'True try type while with yield',
    ),
  ),
  Language(
    'go',
    quoted: const [Quoted('`', escapes: false, lines: true), ..._usual],
    words: _w(
      'any bool break byte case chan const continue default defer else error fallthrough false '
      'float32 float64 for func go goto if import int int8 int16 int32 int64 interface iota map '
      'nil package range return rune select string struct switch true type uint uint8 uint16 '
      'uint32 uint64 uintptr var',
    ),
  ),
  Language(
    'java',
    quoted: const [Quoted('"""', lines: true), ..._usual],
    words: _w(
      'abstract as assert boolean break by byte case catch char class companion const constructor '
      'continue data default do double else enum extends false final finally float for fun if '
      'implements import in init inline instanceof int interface internal is lateinit long native '
      'new null object open operator out override package permits private protected public record '
      'return sealed short static strictfp super suspend switch synchronized this throw throws '
      'transient true try typealias val var void volatile when where while yield',
    ),
  ),
  Language(
    'c',
    words: _c,
    quoted: const [
      Quoted('R"(', close: ')"', escapes: false, lines: true),
      ..._usual,
    ],
  ),
  Language(
    'csharp',
    quoted: const [
      Quoted('"""', escapes: false, lines: true),
      Quoted('@"', close: '"', escapes: false, lines: true),
      ..._usual,
    ],
    words: _w(
      'abstract as async await base bool break byte case catch char checked class const continue '
      'decimal default delegate do double else enum event explicit extern false finally fixed '
      'float for foreach get goto if implicit in init int interface internal is lock long '
      'namespace new null object operator out override params private protected public readonly '
      'record ref return sbyte sealed set short sizeof static string struct switch this throw '
      'true try typeof uint ulong unchecked unsafe ushort using var virtual void volatile when '
      'where while yield',
    ),
  ),
  Language(
    'swift',
    nests: true,
    quoted: const [
      Quoted('"""', lines: true),
      Quoted('#"', close: '"#', escapes: false),
      Quoted('"'),
    ],
    words: _w(
      'actor any as associatedtype async await break case catch class continue convenience default '
      'defer deinit do dynamic else enum extension fallthrough false fileprivate final for func '
      'get guard if import in init inout internal is isolated lazy let mutating nil nonisolated '
      'nonmutating open operator optional override private protocol public repeat required rethrows '
      'return self set some static struct subscript super switch throw throws true try typealias '
      'unowned var weak where while',
    ),
  ),
  Language(
    'ruby',
    line: const ['#'],
    block: null,
    inWord: '?!',
    words: _w(
      'alias and begin break case class def defined? do else elsif end ensure false for if in '
      'module next nil not or redo rescue retry return self super then true undef unless until '
      'when while yield require require_relative attr_reader attr_writer attr_accessor',
    ),
  ),
  Language(
    'php',
    line: const ['//', '#'],
    words: _w(
      'abstract and array as break callable case catch class clone const continue declare default '
      'do echo else elseif enum extends false final finally fn for foreach function global goto if '
      'implements include include_once instanceof insteadof interface isset list match namespace '
      'new null or print private protected public readonly require require_once return static '
      'switch throw trait true try unset use var while xor yield',
    ),
  ),
  Language(
    'shell',
    line: const ['#'],
    block: null,
    quoted: const [Quoted('"', lines: true), Quoted("'", escapes: false, lines: true)],
    words: _shell,
    types: false,
    inWord: '-',
  ),
  Language(
    'sql',
    line: const ['--'],
    quoted: const [Quoted("'", escapes: false, lines: true), Quoted('"', escapes: false)],
    anyCase: true,
    types: false,
    words: _w(
      'add all alter and as asc begin between bigint boolean by cascade case check column commit '
      'constraint create cross current default delete desc distinct drop else end exists explain '
      'false foreign from full group having if in index inner insert int integer into is join key '
      'left like limit not null numeric offset on or order outer over partition primary references '
      'replace returning right rollback select set table text then timestamp to transaction '
      'trigger true union unique update using values varchar view when where with without',
    ),
  ),
  Language('json', quoted: const [Quoted('"')], words: _w('true false null'), types: false),
  Language(
    'yaml',
    line: const ['#'],
    block: null,
    words: _w('true false null yes no on off'),
    types: false,
    inWord: '-.',
    keys: true,
  ),
  Language(
    'toml',
    line: const ['#'],
    block: null,
    quoted: const [
      Quoted('"""', lines: true),
      Quoted("'''", escapes: false, lines: true),
      Quoted('"'),
      Quoted("'", escapes: false),
    ],
    words: _w('true false inf nan'),
    types: false,
    inWord: '-.',
    keys: true,
  ),
  const Language('html', line: [], block: ('<!--', '-->'), types: false, inWord: '-', tags: true),
  Language(
    'css',
    line: const [],
    words: _w('important media import supports keyframes font-face layer container from to'),
    types: false,
    inWord: '-',
    keys: true,
  ),
  Language(
    'dockerfile',
    line: const ['#'],
    block: null,
    types: false,
    words: _w(
      'ADD ARG AS CMD COPY ENTRYPOINT ENV EXPOSE FROM HEALTHCHECK LABEL ONBUILD RUN SHELL '
      'STOPSIGNAL USER VOLUME WORKDIR',
    ),
  ),
];

final Map<String, Language> _byName = {
  for (final l in _all) l.name: l,
  for (final MapEntry(:key, :value) in const {
    'rust': 'rs',
    'typescript': 'ts tsx js jsx mjs cjs mts cts javascript javascriptreact typescriptreact',
    'python': 'py pyi python3 starlark bzl',
    'go': 'golang',
    'java': 'kt kts kotlin scala groovy gradle',
    'c': 'h cc cpp cxx hpp hh hxx c++ m mm objc objective-c metal frag vert glsl ino',
    'csharp': 'cs c#',
    'ruby': 'rb rake gemfile rakefile podfile',
    'shell': 'sh bash zsh ksh fish console shellscript shell-session',
    'sql': 'psql mysql sqlite postgresql',
    'json': 'jsonc json5 jsonl arb webmanifest',
    'yaml': 'yml',
    'toml': 'ini cfg conf lock properties',
    'html': 'xml svg xhtml vue svelte plist xib htm xsd',
    'css': 'scss less sass',
    'dockerfile': 'docker containerfile',
  }.entries)
    for (final other in value.split(' ')) other: _all.firstWhere((l) => l.name == key),
};

/// Words that say that there is nothing to colour.
const _plain = {'text', 'txt', 'plain', 'plaintext', 'log', 'output', 'csv', 'tsv'};

/// The language of a fence's word or of a file, by its name; null: not known.
Language? languageOf(String name) {
  final n = name.trim().toLowerCase();
  return _byName[n.split(RegExp('[ ,{]')).first];
}

Language? languageOfFile(String path) {
  final name = path.substring(path.lastIndexOf('/') + 1).toLowerCase();
  if (_byName[name] case final l?) return l;
  if (name.startsWith('dockerfile')) return _byName['dockerfile'];
  final dot = name.lastIndexOf('.');
  return dot < 0 ? null : _byName[name.substring(dot + 1)];
}

/// Whether a fence's word or a file's name says that it is no code.
bool isPlain(String name) {
  final n = name.trim().toLowerCase();
  return _plain.contains(n) || _plain.contains(n.substring(n.lastIndexOf('.') + 1));
}

bool _letter(int c) =>
    c >= 0x61 && c <= 0x7A || c >= 0x41 && c <= 0x5A || c == 0x5F || c == 0x24 || c > 0x7F;
bool _digit(int c) => c >= 0x30 && c <= 0x39;
bool _capital(int c) => c >= 0x41 && c <= 0x5A;

/// What a line leaves open: nothing, one of the language's strings, or so many comments.
const int nothingOpen = 0, _comment = 1000;

/// Goes over one line, once, from left to right: [part] is told what stands where. Answers with
/// what it leaves open for the next.
int lex(Language l, String s, int open, [void Function(int from, int to, Part)? part]) {
  final n = s.length;
  var i = 0;

  // From [from], up to where the comment ends, and how deep it still is.
  (int, int) comment(int from, int deep) {
    final (begins, ends) = l.block!;
    var at = from;
    while (at < n) {
      if (s.startsWith(ends, at)) {
        at += ends.length;
        if (--deep == 0) return (at, 0);
      } else if (l.nests && s.startsWith(begins, at)) {
        at += begins.length;
        if (deep < 1000) deep++;
      } else {
        at++;
      }
    }
    return (n, deep);
  }

  // From [from], up to where the string ends, and whether it has.
  (int, bool) string(int from, Quoted q) {
    var at = from;
    while (at < n) {
      if (q.escapes && s.codeUnitAt(at) == 0x5C) {
        at += 2;
      } else if (s.startsWith(q.close, at)) {
        return (at + q.close.length, true);
      } else {
        at++;
      }
    }
    return (n, false);
  }

  if (open >= _comment && l.block != null) {
    final (to, deep) = comment(0, open - _comment);
    if (to > 0) part?.call(0, to, Part.comment);
    if (deep > 0) return _comment + deep;
    i = to;
  } else if (open > 0 && open <= l.quoted.length) {
    final (to, closed) = string(0, l.quoted[open - 1]);
    if (to > 0) part?.call(0, to, Part.string);
    if (!closed) return open;
    i = to;
  }

  next:
  while (i < n) {
    final c = s.codeUnitAt(i);
    if (c == 0x20 || c == 0x09) {
      i++;
      continue;
    }
    if (l.block case (final begins, _) when s.startsWith(begins, i)) {
      final (to, deep) = comment(i + begins.length, 1);
      part?.call(i, to, Part.comment);
      if (deep > 0) return _comment + deep;
      i = to;
      continue;
    }
    for (final mark in l.line) {
      // `#` in the middle of a word is none, as in a shell's `$#` and `a#b`.
      if (s.startsWith(mark, i) && (mark != '#' || i == 0 || s.codeUnitAt(i - 1) <= 0x20)) {
        part?.call(i, n, Part.comment);
        return nothingOpen;
      }
    }
    for (final (k, q) in l.quoted.indexed) {
      if (!s.startsWith(q.open, i)) continue;
      final before = i == 0 ? 0 : s.codeUnitAt(i - 1);
      // Of words that are not code, an apostrophe is none.
      if (l.tags ? before != 0x3D : l.keys && (_letter(before) || _digit(before))) continue;
      final (to, closed) = string(i + q.open.length, q);
      part?.call(i, to, Part.string);
      if (!closed && q.lines) return k + 1;
      i = to;
      continue next;
    }
    if (c == 0x27 && l.name == 'rust') {
      // `'a'` and `'\n'` are characters; `'a` is a lifetime.
      final to = i + 1 < n && s.codeUnitAt(i + 1) == 0x5C ? s.indexOf("'", i + 3) : i + 2;
      if (to > i + 1 && to < n && s.codeUnitAt(to) == 0x27) {
        part?.call(i, to + 1, Part.string);
        i = to + 1;
        continue;
      }
    }
    if (l.tags && c == 0x3C) {
      var to = i + 1;
      if (to < n && s.codeUnitAt(to) == 0x2F) to++;
      final from = to;
      while (to < n && (_letter(s.codeUnitAt(to)) || _digit(s.codeUnitAt(to)) || _in(l, s, to))) {
        to++;
      }
      if (to > from) part?.call(from, to, Part.keyword);
      i = to > i ? to : i + 1;
      continue;
    }
    if (_digit(c)) {
      var to = i + 1;
      while (to < n) {
        final d = s.codeUnitAt(to);
        final more =
            _digit(d) ||
            _letter(d) ||
            // `1..n` is a range, and `1.max()` a call.
            d == 0x2E && to + 1 < n && _digit(s.codeUnitAt(to + 1));
        if (!more) break;
        to++;
      }
      part?.call(i, to, Part.number);
      i = to;
      continue;
    }
    if (_letter(c)) {
      var to = i + 1;
      while (to < n && (_letter(s.codeUnitAt(to)) || _digit(s.codeUnitAt(to)) || _in(l, s, to))) {
        to++;
      }
      final word = s.substring(i, to);
      final after = to < n ? s.codeUnitAt(to) : 0;
      final what = l.words.contains(l.anyCase ? word.toLowerCase() : word)
          ? Part.keyword
          : l.keys && (after == 0x3A || after == 0x3D || s.startsWith(' =', to))
          ? Part.call
          : l.types && _capital(c)
          ? Part.type
          : after == 0x28 || after == 0x21 && l.name == 'rust'
          ? Part.call
          : null;
      if (what != null) part?.call(i, to, what);
      i = to;
      continue;
    }
    i++;
  }
  return nothingOpen;
}

bool _in(Language l, String s, int at) => l.inWord.isNotEmpty && l.inWord.contains(s[at]);

/// What is open where each line begins.
Uint16List opens(Language l, List<String> lines) {
  final all = Uint16List(lines.length);
  var open = nothingOpen;
  for (var i = 0; i < lines.length; i++) {
    all[i] = open;
    open = lex(l, lines[i], open);
  }
  return all;
}
