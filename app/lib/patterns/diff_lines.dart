import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../transcript/safe_text.dart';
import '../ui/press.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'highlight.dart';
import 'languages.dart';
import 'models.dart';
import 'transcript_parts.dart';

/// Which side of a change a range of lines is on: both as one, what was, what is.
enum DiffSide { both, was, now }

/// Something that stands under a range of lines of a change; under none, over all of them.
class DiffNote {
  const DiffNote(this.lines, this.child, {this.side = DiffSide.both});
  final DiffSide side;
  final List<DiffLine> lines;
  final Widget child;
}

/// The part of the diff each line is in: a range does not go on into another.
Map<DiffLine, int> hunksOf(List<DiffLine> lines) {
  final out = <DiffLine, int>{};
  var n = 0;
  for (final l in lines) {
    if (l.start) n++;
    out[l] = n;
  }
  return out;
}

/// The lines of one side, in order.
List<DiffLine> sideOf(List<DiffLine> lines, DiffSide side) => switch (side) {
  DiffSide.both => lines,
  DiffSide.was => [
    for (final l in lines)
      if (l.kind != DiffKind.add) l,
  ],
  DiffSide.now => [
    for (final l in lines)
      if (l.kind != DiffKind.remove) l,
  ],
};

/// From one of [lines] to another, in order, ended where a part of the diff ends.
List<DiffLine> rangeOf(List<DiffLine> lines, Map<DiffLine, int> hunks, int from, int to) {
  if (from < 0 || from >= lines.length) return const [];
  final by = to < from ? -1 : 1, hunk = hunks[lines[from]];
  var end = from;
  while (end != to && end + by >= 0 && end + by < lines.length) {
    if (hunks[lines[end + by]] != hunk) break;
    end += by;
  }
  return lines.sublist(from < end ? from : end, (from < end ? end : from) + 1);
}

/// `12`, `12 to 18`, or `removed lines 5 to 6`: how a range is named.
String rangeWords(List<DiffLine> lines) {
  if (lines.isEmpty) return 'the file';
  final now = [
    for (final l in lines)
      if (l.kind != DiffKind.remove) l.number,
  ];
  final of = now.isEmpty ? [for (final l in lines) l.number] : now;
  final from = of.first, to = of.last;
  if (lines.length == 1) return 'line $from';
  final gone = now.isEmpty ? 'removed ' : '';
  return from == to ? '${gone}line $from' : '${gone}lines $from to $to';
}

/// The lines of one file's change. With [onRange] some of them can be chosen: by a press, by going
/// along their numbers with the button held, by Shift and a press; and by the keyboard, for which all
/// of them are one stop.
class DiffLines extends StatefulWidget {
  const DiffLines(
    this.lines, {
    super.key,
    this.onRange,
    this.notes = const [],
    this.shape = const DiffShape(),
    this.name = '',
    this.lit,
    this.litKey,
    this.path,
  });

  /// Of the file: its language follows from it.
  final String? path;
  final List<DiffLine> lines;
  final DiffShape shape;

  /// Whose lines they are, for whoever hears it.
  final String name;

  /// Lines were chosen, on one side.
  final void Function(DiffSide side, List<DiffLine> lines)? onRange;
  final List<DiffNote> notes;

  /// The line something was found in, and what finds its place.
  final DiffLine? lit;
  final GlobalKey? litKey;
  @override
  State<DiffLines> createState() => _DiffLinesState();
}

class _DiffLinesState extends State<DiffLines> {
  final _node = FocusNode(debugLabel: 'lines');
  final _cursor = GlobalKey();

  /// What is being chosen: on which side, from where to where.
  DiffSide _side = DiffSide.both;
  int _from = -1, _to = -1;
  bool _dragging = false, _ring = false;

  /// Where Shift goes on from.
  (DiffSide, DiffLine)? _last;

  late List<DiffLine> _shown;
  late Map<DiffLine, int> _hunks;
  Language? _language;
  Map<DiffLine, int> _open = const {};

  @override
  void initState() {
    super.initState();
    _take();
  }

  void _take() {
    _shown = widget.shape.space ? widget.lines : withoutSpace(widget.lines);
    _hunks = hunksOf(_shown);
    final path = widget.path;
    _language = path == null ? null : languageOfFile(path);
    _open = switch (_language) {
      final l? => _opens(l, _shown),
      null => const {},
    };
  }

  /// What is open where each of [shown] begins, as it was and as it is. Before a part of the file
  /// that is not here, nothing is known, and nothing is taken to be open.
  static Map<DiffLine, int> _opens(Language l, List<DiffLine> shown) {
    final all = Map<DiffLine, int>.identity();
    var was = nothingOpen, now = nothingOpen;
    for (final d in shown) {
      if (d.start) was = now = nothingOpen;
      all[d] = d.kind == DiffKind.remove ? was : now;
      if (d.kind != DiffKind.add) was = lex(l, d.text, was);
      if (d.kind != DiffKind.remove) now = lex(l, d.text, now);
    }
    return all;
  }

  @override
  void didUpdateWidget(DiffLines old) {
    super.didUpdateWidget(old);
    if (identical(old.lines, widget.lines) &&
        old.shape == widget.shape &&
        old.path == widget.path) {
      return;
    }
    _take();
    _from = _to = -1;
    _dragging = false;
  }

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  List<DiffLine> get _chosen =>
      _from < 0 ? const [] : rangeOf(sideOf(_shown, _side), _hunks, _from, _to);

  void _give(DiffSide side, List<DiffLine> lines) {
    if (lines.isEmpty) return;
    _last = (side, lines.first);
    setState(() => _from = _to = -1);
    widget.onRange!(side, lines);
  }

  /// A line was pressed: it alone, or with Shift all from the one before.
  void _pressedOn(DiffSide side, DiffLine l) {
    final all = sideOf(_shown, side);
    final from = switch (_last) {
      (final s, final f) when HardwareKeyboard.instance.isShiftPressed && s == side => all.indexOf(
        f,
      ),
      _ => -1,
    };
    final to = all.indexOf(l);
    _give(side, from < 0 ? [l] : rangeOf(all, _hunks, from, to));
  }

  void _down(DiffSide side, DiffLine l) {
    if (HardwareKeyboard.instance.isShiftPressed && _last?.$1 == side) return _pressedOn(side, l);
    setState(() {
      _side = side;
      _from = _to = sideOf(_shown, side).indexOf(l);
      _dragging = true;
    });
  }

  void _over(DiffSide side, DiffLine l) {
    if (!_dragging || side != _side) return;
    setState(() => _to = sideOf(_shown, side).indexOf(l));
  }

  void _up() {
    if (!_dragging) return;
    _dragging = false;
    _give(_side, _chosen);
  }

  KeyEventResult _key(FocusNode n, KeyEvent e) {
    // What is written under a line is its own.
    if (!n.hasPrimaryFocus || e is KeyUpEvent) return KeyEventResult.ignored;
    final k = HardwareKeyboard.instance;
    if (k.isControlPressed || k.isMetaPressed || k.isAltPressed) return KeyEventResult.ignored;
    final all = sideOf(_shown, _side);
    void to(int i, {required bool wide}) {
      setState(() {
        _to = i.clamp(0, all.length - 1);
        if (!wide || _from < 0) _from = _to;
      });
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (_cursor.currentContext case final x?) {
          for (final p in [
            ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
            ScrollPositionAlignmentPolicy.keepVisibleAtStart,
          ]) {
            Scrollable.ensureVisible(x, alignmentPolicy: p);
          }
        }
      });
    }

    switch (e.logicalKey) {
      case LogicalKeyboardKey.arrowDown || LogicalKeyboardKey.arrowUp:
        final by = e.logicalKey == LogicalKeyboardKey.arrowDown ? 1 : -1;
        if (_from < 0) {
          // Where something changes first.
          final first = all.indexWhere((l) => l.kind != DiffKind.same);
          to(first < 0 ? 0 : first, wide: false);
        } else {
          to(_to + by, wide: k.isShiftPressed);
        }
      case LogicalKeyboardKey.home when _from >= 0:
        to(0, wide: k.isShiftPressed);
      case LogicalKeyboardKey.end when _from >= 0:
        to(all.length - 1, wide: k.isShiftPressed);
      case LogicalKeyboardKey.arrowLeft || LogicalKeyboardKey.arrowRight when _sides:
        final now = _from < 0 ? null : all[_to];
        final side = e.logicalKey == LogicalKeyboardKey.arrowLeft ? DiffSide.was : DiffSide.now;
        if (side == _side) return KeyEventResult.handled;
        _side = side;
        final there = sideOf(_shown, side);
        final at = now == null
            ? 0
            : there.indexWhere((l) => l == now || l.number >= now.number).clamp(0, there.length);
        to(at, wide: false);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter when _from >= 0:
        if (e is KeyDownEvent) _give(_side, _chosen);
      case LogicalKeyboardKey.escape when _from >= 0:
        setState(() => _from = _to = -1);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  /// It is laid out in two sides.
  bool _sides = false;

  Color _fill(AxColors c, DiffKind k) => switch (k) {
    DiffKind.add => c.diffAdd,
    DiffKind.remove => c.diffRemove,
    DiffKind.same => const Color(0x00000000),
  };

  Widget _text(AxTheme t, DiffLine l) => Text.rich(
    highlight(
      literal(l.text),
      t.type.codeSmall,
      t.colors,
      language: _language,
      open: _open[l] ?? nothingOpen,
    ),
    style: t.type.codeSmall,
    maxLines: widget.shape.wrap ? null : 1,
    softWrap: widget.shape.wrap,
    overflow: widget.shape.wrap ? TextOverflow.clip : TextOverflow.fade,
  );

  Widget _number(AxTheme t, int n) => SizedBox(
    width: 34,
    child: Text(
      n > 0 ? '$n' : '',
      textAlign: TextAlign.right,
      style: t.type.codeSmall.ink(t.colors.ink3),
    ),
  );

  Widget _line(AxTheme t, DiffLine l, Set<DiffLine> chosen) {
    final c = t.colors;
    return _pressed(
      t,
      DiffSide.both,
      l,
      chosen,
      fill: _fill(c, l.kind),
      gutter: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _number(t, l.number),
          SizedBox(
            width: 22,
            child: Text(
              switch (l.kind) {
                DiffKind.add => '+',
                DiffKind.remove => '−',
                DiffKind.same => '',
              },
              textAlign: TextAlign.center,
              style: t.type.codeSmall.ink(l.kind == DiffKind.add ? c.doneText : c.faultText),
            ),
          ),
        ],
      ),
    );
  }

  /// One side of a row: what it was or what it is, or nothing.
  Widget _half(AxTheme t, DiffLine? l, Set<DiffLine> chosen, {required bool left}) {
    if (l == null) return const SizedBox.shrink();
    final kind = l.kind == DiffKind.same ? DiffKind.same : (left ? DiffKind.remove : DiffKind.add);
    return _pressed(
      t,
      left ? DiffSide.was : DiffSide.now,
      l,
      chosen,
      fill: _fill(t.colors, kind),
      gutter: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _number(t, l.kind == DiffKind.same && left ? (l.was > 0 ? l.was : 0) : l.number),
          const SizedBox(width: 10),
        ],
      ),
    );
  }

  Widget _pressed(
    AxTheme t,
    DiffSide side,
    DiffLine l,
    Set<DiffLine> chosen, {
    required Color fill,
    required Widget gutter,
  }) {
    final c = t.colors;
    final text = _text(t, l);
    final cursor = _from >= 0 && !_dragging && side == _side && l == _at(side);
    Widget line = ColoredBox(
      key: cursor ? _cursor : null,
      color: fill,
      child: ColoredBox(
        color: l == widget.lit
            ? c.tinted(c.attention)
            : chosen.contains(l)
            ? c.selected
            : const Color(0x00000000),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (widget.onRange == null)
              gutter
            else
              Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (e) => e.buttons == kPrimaryButton ? _down(side, l) : null,
                onPointerUp: (_) => _up(),
                onPointerCancel: (_) => setState(() {
                  _dragging = false;
                  _from = _to = -1;
                }),
                child: gutter,
              ),
            Expanded(
              child: widget.onRange == null
                  ? text
                  : GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      excludeFromSemantics: true,
                      onTap: () => _pressedOn(side, l),
                      child: text,
                    ),
            ),
          ],
        ),
      ),
    );
    if (widget.onRange != null) {
      line = MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => _over(side, l),
        child: line,
      );
    }
    return l == widget.lit && (side != DiffSide.was || l.kind == DiffKind.remove)
        ? KeyedSubtree(key: widget.litKey, child: line)
        : line;
  }

  /// The line the cursor is on.
  DiffLine? _at(DiffSide side) {
    final all = sideOf(_shown, side);
    return _to >= 0 && _to < all.length ? all[_to] : null;
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final chosen = _chosen;
    // Of each side: what is being chosen, and what something stands under.
    Set<DiffLine> on(DiffSide side) => {
      if (side == _side) ...chosen,
      for (final n in widget.notes)
        if (n.side == side || n.side == DiffSide.both || side == DiffSide.both) ...n.lines,
    };
    final gap = SizedBox(
      height: 10,
      child: Center(child: Text('· · ·', style: t.type.codeSmall.ink(c.ink4))),
    );
    final lines = LayoutBuilder(
      builder: (context, box) {
        _sides = widget.shape.side && box.maxWidth >= DiffShape.room;
        if (_sides != (_side != DiffSide.both)) {
          _side = _sides ? DiffSide.now : DiffSide.both;
          _from = _to = -1;
        }
        List<Widget> under(DiffLine? l, DiffLine? r) => [
          for (final n in widget.notes)
            if (n.lines.isNotEmpty && (n.lines.last == l || n.lines.last == r)) n.child,
        ];
        final rows = <Widget>[
          for (final n in widget.notes)
            if (n.lines.isEmpty) n.child,
        ];
        if (_sides) {
          final was = on(DiffSide.was), now = on(DiffSide.now);
          for (final (l, r) in sideBySide(_shown)) {
            final first = l ?? r!;
            if (first.start) rows.add(gap);
            rows
              ..add(
                IntrinsicHeight(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Expanded(child: _half(t, l, was, left: true)),
                      const SizedBox(width: 2),
                      Expanded(child: _half(t, r, now, left: false)),
                    ],
                  ),
                ),
              )
              ..addAll(under(l, r));
          }
        } else {
          final both = on(DiffSide.both);
          for (final l in _shown) {
            if (l.start) rows.add(gap);
            rows
              ..add(_line(t, l, both))
              ..addAll(under(l, null));
          }
        }
        return ClipPath(
          clipper: const ContinuousClip(AxRadius.block),
          child: ColoredBox(
            color: c.block.fill,
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: rows),
            ),
          ),
        );
      },
    );
    if (widget.onRange == null) return lines;
    final words = chosen.isEmpty
        ? ''
        : [
            _capital(rangeWords(chosen)),
            if (chosen.every((l) => l.kind == DiffKind.add)) 'added',
            if (chosen.every((l) => l.kind == DiffKind.remove)) 'removed',
            if (chosen.length == 1) literal(cutTo(chosen.single.text, 200)),
          ].join(', ');
    return Semantics(
      container: true,
      explicitChildNodes: true,
      focusable: true,
      focused: _node.hasPrimaryFocus,
      liveRegion: _node.hasPrimaryFocus,
      label: 'Lines of ${widget.name}',
      value: words,
      hint: 'Up and Down choose a line, Shift more of them, Enter comments',
      child: Focus(
        focusNode: _node,
        onKeyEvent: _key,
        onFocusChange: (_) => setState(() {
          _ring =
              _node.hasPrimaryFocus &&
              FocusManager.instance.highlightMode == FocusHighlightMode.traditional;
          if (!_node.hasFocus && !_dragging) _from = _to = -1;
        }),
        child: CustomPaint(
          foregroundPainter: _ring ? FocusRing(c.focus, AxRadius.block) : null,
          child: lines,
        ),
      ),
    );
  }
}

String _capital(String s) => s.isEmpty ? s : s[0].toUpperCase() + s.substring(1);
