/// Inline Markdown, by a hand-written scanner: linear in practice, bounded in the worst case, and
/// never in a position to load anything.
library;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../ui/tokens.dart';
import 'links.dart';
import 'markdown.dart';
import 'safe_text.dart';

const _code = 1, _strong = 2, _em = 4, _del = 8;

/// A stretch of text with one style. [url] is set inside a link.
class InlineRun {
  InlineRun(this.text, this.style, [this.url]);
  final String text;
  int style;
  String? url;
  bool get code => style & _code != 0;
  bool get strong => style & _strong != 0;
  bool get em => style & _em != 0;
  bool get del => style & _del != 0;
}

class _Delimiter {
  _Delimiter(this.char, this.count, this.at, {required this.opens, required this.closes});
  final String char;
  int count;

  /// Index in the runs of its own literal text.
  final int at;
  final bool opens, closes;
}

const _maxOpen = 64, _maxUrl = 2000;
const _entities = {'lt': '<', 'gt': '>', 'amp': '&', 'quot': '"', 'apos': "'", 'nbsp': ' '};
bool _space(String? c) => c == null || c.trim().isEmpty;
final _word = RegExp(r'[\p{L}\p{N}_]', unicode: true);
final _sign = RegExp(r'[\p{P}\p{S}]', unicode: true);
bool _punct(String? c) => c != null && _sign.hasMatch(c);

/// The runs of one block's text.
List<InlineRun> inlineRuns(String source) {
  final s = flow(visible(source));
  final out = <InlineRun>[];
  final lit = StringBuffer();
  final stack = <_Delimiter>[];
  final brackets = <(int, int)>[]; // index in out, position in s
  final noCloser = <int>{};

  void flush() {
    if (lit.isEmpty) return;
    out.add(InlineRun(lit.toString(), 0));
    lit.clear();
  }

  void mark(int from, int bit) {
    for (var k = from; k < out.length; k++) {
      out[k].style |= bit;
    }
  }

  var i = 0;
  while (i < s.length) {
    final c = s[i];
    switch (c) {
      case r'\'
          when i + 1 < s.length &&
              r'!"#$%&'
                      "'"
                      r'()*+,-./:;<=>?@[\]^_`{|}~'
                  .contains(s[i + 1]):
        lit.write(s[i + 1]);
        i += 2;
      case '`':
        var n = i;
        while (n < s.length && s[n] == '`') {
          n++;
        }
        final len = n - i;
        var close = -1;
        if (!noCloser.contains(len)) {
          var k = n;
          while (k < s.length) {
            k = s.indexOf('`', k);
            if (k < 0) break;
            var e = k;
            while (e < s.length && s[e] == '`') {
              e++;
            }
            if (e - k == len) {
              close = k;
              break;
            }
            k = e;
          }
          if (close < 0) noCloser.add(len);
        }
        if (close < 0) {
          lit.write(s.substring(i, n));
          i = n;
        } else {
          flush();
          var body = s.substring(n, close);
          if (body.length > 2 &&
              body.startsWith(' ') &&
              body.endsWith(' ') &&
              body.trim().isNotEmpty) {
            body = body.substring(1, body.length - 1);
          }
          out.add(InlineRun(literal(body), _code));
          i = close + len;
        }
      case '*' || '_' || '~':
        var n = i;
        while (n < s.length && s[n] == c) {
          n++;
        }
        final len = n - i;
        final before = i == 0 ? null : s[i - 1], after = n < s.length ? s[n] : null;
        if (c == '~' && len != 2) {
          lit.write(s.substring(i, n));
          i = n;
          break;
        }
        final left = !_space(after) && (!_punct(after) || _space(before) || _punct(before));
        final right = !_space(before) && (!_punct(before) || _space(after) || _punct(after));
        var opens = left, closes = right;
        if (c == '_') {
          opens = left && (!right || _punct(before));
          closes = right && (!left || _punct(after));
        }
        flush();
        var rest = len;
        if (closes) {
          for (var k = stack.length - 1; k >= 0 && rest > 0; k--) {
            final o = stack[k];
            if (o.char != c || !o.opens) continue;
            // CommonMark's rule of three.
            if ((o.closes || opens) &&
                (o.count + len) % 3 == 0 &&
                (o.count % 3 != 0 || len % 3 != 0)) {
              continue;
            }
            while (rest > 0 && o.count > 0) {
              final two = rest >= 2 && o.count >= 2;
              if (c == '~' && !two) break;
              mark(
                o.at + 1,
                c == '~'
                    ? _del
                    : two
                    ? _strong
                    : _em,
              );
              rest -= two ? 2 : 1;
              o.count -= two ? 2 : 1;
            }
            stack.length = o.count > 0 ? k + 1 : k;
            out[o.at] = InlineRun(c * o.count, out[o.at].style);
          }
        }
        if (rest > 0) {
          out.add(InlineRun(c * rest, 0));
          if (opens && stack.length < _maxOpen) {
            stack.add(_Delimiter(c, rest, out.length - 1, opens: opens, closes: closes));
          }
        }
        i = n;
      case '!' when i + 1 < s.length && s[i + 1] == '[':
        i++; // an image is shown as a link with its words
      case '[':
        flush();
        out.add(InlineRun('[', 0));
        if (brackets.length < _maxOpen) brackets.add((out.length - 1, i));
        i++;
      case ']':
        if (brackets.isEmpty) {
          lit.write(c);
          i++;
          break;
        }
        final (open, _) = brackets.removeLast();
        final url = i + 1 < s.length && s[i + 1] == '(' ? _destination(s, i + 2) : null;
        if (url == null) {
          lit.write(c);
          i++;
          break;
        }
        flush();
        out[open] = InlineRun('', 0);
        var words = false;
        for (var k = open + 1; k < out.length; k++) {
          out[k].url = url.$1;
          words = words || out[k].text.isNotEmpty;
        }
        if (!words) out.add(InlineRun(url.$1, 0, url.$1));
        // Emphasis does not reach out of a link, and a link holds no other.
        stack.removeWhere((d) => d.at > open);
        brackets.clear();
        i = url.$2;
      case '&':
        final e = s.indexOf(';', i);
        final name = e > i && e - i < 10 ? s.substring(i + 1, e) : '';
        final num = name.startsWith('#')
            ? int.tryParse(
                name.startsWith('#x') ? name.substring(2) : name.substring(1),
                radix: name.startsWith('#x') ? 16 : 10,
              )
            : null;
        if (_entities[name] case final t?) {
          lit.write(t);
          i = e + 1;
        } else if (num != null && num > 0 && num <= 0x10FFFF && (num < 0xD800 || num > 0xDFFF)) {
          lit.write(visible(String.fromCharCode(num)));
          i = e + 1;
        } else {
          lit.write(c);
          i++;
        }
      case '<':
        final e = s.indexOf('>', i);
        final body = e > i && e - i < _maxUrl ? s.substring(i + 1, e) : '';
        if (RegExp(r'^https?://\S+$').hasMatch(body)) {
          flush();
          out.add(InlineRun(body, 0, body));
          i = e + 1;
        } else if (body == 'br' || body == 'br/' || body == 'br /') {
          lit.write('\n');
          i = e + 1;
        } else {
          lit.write(c);
          i++;
        }
      case 'h'
          when (s.startsWith('https://', i) || s.startsWith('http://', i)) &&
              (i == 0 || !_word.hasMatch(s[i - 1])):
        var n = i;
        var paren = 0, square = 0;
        while (n < s.length && n - i < _maxUrl && !_space(s[n]) && !'<>"`'.contains(s[n])) {
          if (s[n] == '(') paren++;
          if (s[n] == ')' && --paren < 0) break;
          if (s[n] == '[') square++;
          if (s[n] == ']' && --square < 0) break;
          n++;
        }
        while (n > i + 8 && '.,;:!?\'"*_'.contains(s[n - 1])) {
          n--;
        }
        flush();
        final url = s.substring(i, n);
        out.add(InlineRun(url, 0, url));
        i = n;
      case _:
        lit.write(c);
        i++;
    }
  }
  flush();
  return out.where((r) => r.text.isNotEmpty).toList();
}

/// A link's destination from [at] (after the parenthesis), and where the link ends.
(String, int)? _destination(String s, int at) {
  var i = at;
  while (i < s.length && s[i] == ' ') {
    i++;
  }
  // A destination in angle brackets may hold spaces.
  if (i < s.length && s[i] == '<') {
    final e = s.indexOf('>', i);
    final nl = s.indexOf('\n', i);
    if (e > i && e - i < _maxUrl && (nl < 0 || nl > e)) {
      final end = s.indexOf(')', e);
      final url = s.substring(i + 1, e);
      return url.isEmpty || end < 0 || end - e > 300 ? null : (url, end + 1);
    }
  }
  final from = i;
  var depth = 0;
  while (i < s.length && i - from < _maxUrl) {
    final c = s[i];
    if (c == '(') depth++;
    if (c == ')' && depth-- == 0) break;
    if (_space(c)) break;
    i++;
  }
  final url = s.substring(from, i);
  // An optional title, which is not shown.
  final end = s.indexOf(')', i);
  if (url.isEmpty || end < 0 || end - i > 300) return null;
  return (url, end + 1);
}

/// [onLink] is asked, never bypassed: a person sees the address before anything opens it. With
/// [links] they are taken there, and one that leads nowhere is words, with where it says it leads.
TextSpan inlineSpan(
  String source,
  TextStyle base,
  TextStyle code,
  AxColors c, {
  void Function(String url)? onLink,
  LinkScope? links,
  List<GestureRecognizer>? recognizers,
}) {
  final runs = inlineRuns(source);
  if (links == null || recognizers == null) {
    return TextSpan(
      style: base,
      children: [for (final r in runs) _span(r, code, c, onLink, recognizers)],
    );
  }
  final out = <InlineSpan>[];
  for (final (words, url, all) in linkedRuns(runs)) {
    final link = url == null ? null : linkOf(url, words, root: links.root);
    void Function()? press({required bool asks, required Rect? Function() at}) => link == null
        ? null
        : () {
            if (at() case final r?) links.onLink(link, r, asks: asks);
          };
    for (final r in all) {
      Offset? where;
      Rect? at() => where == null ? null : (where! - const Offset(8, 10)) & const Size(16, 20);
      TapGestureRecognizer? tap;
      if (link != null) {
        tap = TapGestureRecognizer()
          ..onTapDown = ((d) => where = d.globalPosition)
          ..onTap = press(asks: false, at: at);
        if (link is WebLink) {
          tap
            ..onSecondaryTapDown = ((d) => where = d.globalPosition)
            ..onSecondaryTap = press(asks: true, at: at);
        }
        recognizers.add(tap);
      }
      // What opens nothing does not look as if it did.
      final shown = link == null && r.url != null ? (InlineRun(r.text, r.style)) : r;
      out.add(_drawn(shown, code, c, tap, links: link != null));
    }
    // Where it says it leads can be read, if that is more than a place on the page.
    if (link == null && url != null && url.contains(':') && !words.contains(url)) {
      out.add(
        TextSpan(
          text: ' (${oneLine(literal(url), 300)})',
          style: TextStyle(color: c.ink3),
        ),
      );
    }
  }
  return TextSpan(style: base, children: out);
}

/// The runs, those of one link together: its words, where it leads, and its runs. A path that is
/// written as code is one too.
Iterable<(String, String?, List<InlineRun>)> linkedRuns(List<InlineRun> runs) sync* {
  for (var i = 0; i < runs.length; i++) {
    final r = runs[i];
    if (r.url == null) {
      yield (r.text, r.code && pathOf(r.text) ? r.text : null, [r]);
      continue;
    }
    var k = i + 1;
    while (k < runs.length && identical(runs[k].url, r.url)) {
      k++;
    }
    final all = runs.sublist(i, k);
    yield (all.map((x) => x.text).join(), r.url, all);
    i = k - 1;
  }
}

/// Whether it reads as the path of a file, also as a whole one.
bool pathOf(String s) => pathIn(s) != null || (s.startsWith('/') && pathIn(s.substring(1)) != null);

/// A path as agents write it, with a line after a colon or `#L`: `src/a.rs:42`, `lib/x.dart#L7`.
/// Only what has a name with an extension, and more than one letter on one side of its dot, so that
/// `e.g` is not taken for a file.
(String, int?)? pathIn(String s) {
  final m = RegExp(
    r'^(?:\./)?((?:[\w@+\-][\w@.+\-]*/)*([\w@+\-][\w@.+\-]*)\.([A-Za-z][A-Za-z0-9]{0,9}))(?:(?::|#L)(\d{1,7})(?::\d+)?)?$',
  ).firstMatch(s.trim());
  if (m == null || m[1]!.contains('..')) return null;
  if (!m[1]!.contains('/') && m[2]!.length < 2 && m[3]!.length < 2) return null;
  return (m[1]!, m[4] == null ? null : int.parse(m[4]!));
}

TextSpan _span(
  InlineRun r,
  TextStyle code,
  AxColors c,
  void Function(String url)? onLink,
  List<GestureRecognizer>? recognizers,
) {
  final to = r.url ?? (r.code && onLink != null && pathIn(r.text) != null ? r.text : null);
  TapGestureRecognizer? tap;
  if (to != null && onLink != null && recognizers != null) {
    tap = TapGestureRecognizer()..onTap = () => onLink(to);
    recognizers.add(tap);
  }
  return _drawn(r, code, c, tap, links: to != null);
}

/// [links]: it is heard as a link, and with [tap] it is one under the hand.
TextSpan _drawn(
  InlineRun r,
  TextStyle code,
  AxColors c,
  GestureRecognizer? tap, {
  required bool links,
}) {
  return TextSpan(
    text: r.text,
    recognizer: tap,
    mouseCursor: tap == null ? null : SystemMouseCursors.click,
    semanticsLabel: links ? '${r.text}, link' : null,
    style: (r.code ? code : const TextStyle()).copyWith(
      fontVariations: r.strong && !r.code ? const [FontVariation('wght', 640)] : null,
      fontStyle: r.em ? FontStyle.italic : null,
      decoration: r.url != null
          ? TextDecoration.underline
          : r.del
          ? TextDecoration.lineThrough
          : null,
      decorationColor: r.url != null ? c.ink4 : null,
      color: r.url != null ? c.liveText : null,
    ),
  );
}

/// Paints a tile under each piece of code in [words], which [child] shows.
class CodeTiles extends SingleChildRenderObjectWidget {
  const CodeTiles({required this.words, required this.color, required super.child, super.key});

  /// As [inlineSpan] made it.
  final TextSpan words;
  final Color color;

  List<TextRange> get _ranges {
    var at = 0;
    final out = <TextRange>[];
    for (final r in words.children ?? const <InlineSpan>[]) {
      final n = (r as TextSpan).text?.length ?? 0;
      // Only code has a family of its own, be it that of the words.
      if (r.style?.fontFamily != null) {
        out.add(TextRange(start: at, end: at + n));
      }
      at += n;
    }
    return out;
  }

  @override
  RenderObject createRenderObject(BuildContext context) => RenderCodeTiles(_ranges, color);
  @override
  void updateRenderObject(BuildContext context, RenderCodeTiles renderObject) => renderObject
    ..ranges = _ranges
    ..color = color;
}

class RenderCodeTiles extends RenderProxyBox {
  RenderCodeTiles(this._ranges, this._color);
  List<TextRange> _ranges;
  List<TextRange> get ranges => _ranges;
  set ranges(List<TextRange> v) {
    if (listEquals(v, _ranges)) return;
    _ranges = v;
    markNeedsPaint();
  }

  Color _color;
  set color(Color v) {
    if (v == _color) return;
    _color = v;
    markNeedsPaint();
  }

  RenderParagraph? _words(RenderObject? o) {
    if (o is RenderParagraph || o == null) return o as RenderParagraph?;
    RenderParagraph? found;
    o.visitChildren((x) => found ??= _words(x));
    return found;
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    if (_ranges.isNotEmpty) {
      if (_words(child) case final p?) {
        final at = offset + p.localToGlobal(Offset.zero, ancestor: this);
        final paint = Paint()..color = _color;
        for (final r in _ranges) {
          for (final b in p.getBoxesForSelection(
            TextSelection(baseOffset: r.start, extentOffset: r.end),
          )) {
            final box = b.toRect().shift(at);
            context.canvas.drawRRect(
              RRect.fromRectAndRadius(
                Rect.fromLTRB(box.left - 2, box.top - 1, box.right + 2, box.bottom + 1),
                const Radius.circular(AxRadius.tick),
              ),
              paint,
            );
          }
        }
      }
    }
    super.paint(context, offset);
  }
}
