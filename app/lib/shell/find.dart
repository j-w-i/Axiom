import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/search.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/marks.dart';
import '../ui/press.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'branches.dart' show ago;
import 'sessions.dart' show folderName;

/// Somewhere to go, or something to do.
class Found {
  const Found(this.label, this.go, {this.detail, this.icon, this.mark, this.keys});
  final String label;
  final String? detail, keys;
  final AxIcon? icon;
  final ServiceMark? mark;
  final VoidCallback go;
}

/// Everything there is to go to, narrowed down by what is written, and under it, where the host can
/// be asked, what was said in all sessions. The arrow keys choose, Enter goes, Escape leaves.
class SearchBox extends StatefulWidget {
  const SearchBox({
    required this.all,
    required this.onClose,
    super.key,
    this.among = 'Search sessions and actions',
    this.search,
    this.known = const {},
    this.onSession,
  });

  /// Asks the host for the words. Null: only [all] is looked through.
  final Future<Searched> Function(String words)? search;

  /// The sessions that are in [all]: what the host has beyond them is shown too.
  final Set<String> known;

  /// Goes to what the host found.
  final void Function(FoundSession)? onSession;

  /// What is looked through, in the empty field.
  final String among;
  final List<Found> all;
  final VoidCallback onClose;

  /// More than this are only counted.
  static const most = 30;

  /// As many stand over what was said, until all are asked for.
  static const few = 6;

  /// How long after a key the host is asked.
  static const rest = Duration(milliseconds: 150);
  @override
  State<SearchBox> createState() => _SearchBoxState();
}

/// What stands in the list.
sealed class _Row {
  const _Row();
}

class _Go extends _Row {
  const _Go(this.found);
  final Found found;
}

class _Rest extends _Row {
  const _Rest(this.n);
  final int n;
}

class _Heading extends _Row {
  const _Heading();
}

class _Said extends _Row {
  const _Said(this.hit);
  final FoundSession hit;
}

class _SearchBoxState extends State<SearchBox> {
  final _words = TextEditingController(), _focus = FocusNode(debugLabel: 'find');
  final _scroll = ScrollController();

  /// Which is chosen, of those that can be.
  int _at = 0;
  static const _row = 34.0, _head = 30.0, _two = 52.0;

  /// What the host found, and for what words. While others are looked for it is seen, and cannot be
  /// gone to.
  Searched? _found;
  String _for = '';

  /// It is being asked; one thing at a time, and then for what is written by then.
  bool _asking = false, _failed = false, _all = false;
  Timer? _soon;

  @override
  void initState() {
    super.initState();
    _words.addListener(_changed);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void didUpdateWidget(SearchBox old) {
    super.didUpdateWidget(old);
    // The host is there again.
    if (old.search == null && widget.search != null) unawaited(_ask());
  }

  String _was = '';
  String get _wanted => widget.search == null ? '' : _was.trim();

  /// What was found is for what is written.
  bool get _fresh => _found != null && _for == _wanted;

  void _changed() {
    if (_words.text == _was) return;
    setState(() {
      _was = _words.text;
      _at = 0;
      _all = _failed = false;
      if (_wanted.isEmpty) _found = null;
    });
    if (_scroll.hasClients) _scroll.jumpTo(0);
    _soon?.cancel();
    if (_wanted.isNotEmpty) _soon = Timer(SearchBox.rest, () => unawaited(_ask()));
  }

  Future<void> _ask() async {
    if (_asking) return;
    final words = _wanted;
    if (words.isEmpty || _fresh) return;
    _asking = true;
    Searched? found;
    try {
      found = await widget.search!(words);
    } on Object {
      // Said under the list: what is there by its name can still be gone to.
    }
    _asking = false;
    if (!mounted) return;
    // What comes for older words is not shown.
    if (words != _wanted) {
      if (!(_soon?.isActive ?? false)) unawaited(_ask());
      return;
    }
    setState(() {
      _failed = found == null;
      _found = found;
      _for = words;
    });
  }

  @override
  void dispose() {
    _soon?.cancel();
    _words.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  List<Found> get _fit {
    final words = _was.toLowerCase().split(' ').where((w) => w.isNotEmpty).toList();
    return [
      for (final f in widget.all)
        if (words.every('${f.label} ${f.detail ?? ''}'.toLowerCase().contains)) f,
      if (_fresh)
        for (final h in _found!.hits)
          if (h.said == null && !widget.known.contains(h.session))
            Found(
              oneLine(h.title, 80),
              () => widget.onSession?.call(h),
              detail: h.workspace == null ? null : folderName(h.workspace!),
            ),
    ];
  }

  List<_Row> _rows(List<Found> fit) {
    final said = [
      for (final h in _found?.hits ?? const <FoundSession>[])
        if (h.said != null) _Said(h),
    ];
    // From the first key on, so that nothing moves when the host has answered. One more is no reason
    // to hide it.
    final short = _wanted.isNotEmpty && !_all && fit.length > SearchBox.few + 1;
    return [
      for (final f in fit.take(short ? SearchBox.few : SearchBox.most)) _Go(f),
      if (short) _Rest(fit.length - SearchBox.few),
      if (said.isNotEmpty) ...[const _Heading(), ...said],
    ];
  }

  bool _can(_Row r) => switch (r) {
    _Go() || _Rest() => true,
    _Heading() => false,
    _Said() => _fresh,
  };

  void _leave() => widget.onClose();

  void _go(_Row r) {
    switch (r) {
      case _Go(:final found):
        widget.onClose();
        found.go();
      case _Rest():
        setState(() => _all = true);
      case _Said(:final hit):
        widget.onClose();
        widget.onSession?.call(hit);
      case _Heading():
    }
  }

  double _height(_Row r) => switch (r) {
    _Go() || _Rest() => _row,
    _Heading() => _head * _larger,
    _Said() => _two * _larger,
  };
  double get _larger => math.max(1, MediaQuery.textScalerOf(context).scale(14) / 14);

  void _by(int d) {
    final rows = _rows(_fit), can = rows.where(_can).toList();
    if (can.isEmpty) return;
    setState(() => _at = (_at + d).clamp(0, can.length - 1));
    if (!_scroll.hasClients) return;
    final p = _scroll.position, i = rows.indexOf(can[_at]);
    final top = rows.take(i).fold(0.0, (y, r) => y + _height(r)), end = top + _height(rows[i]);
    // With the heading over it, or it would not be seen again.
    final from = i > 0 && rows[i - 1] is _Heading ? top - _height(rows[i - 1]) : top;
    if (from < p.pixels) _scroll.jumpTo(from);
    if (end > p.pixels + p.viewportDimension) {
      _scroll.jumpTo(math.min(end - p.viewportDimension, p.maxScrollExtent));
    }
  }

  /// What is to be known of the list, in a line under it.
  String? _note(List<Found> fit, List<_Row> rows) {
    final looking = _wanted.isNotEmpty && !_fresh && !_failed;
    if (rows.isEmpty) return looking ? 'Searching' : _why ?? 'No results';
    if (_why case final w?) return w;
    if (_wanted.isEmpty || _all) {
      final n = fit.length - SearchBox.most;
      if (n > 0) return '$n more';
    }
    return _fresh && _found!.more ? 'There is more. Another word narrows it.' : null;
  }

  String? get _why {
    if (_failed) return 'What was said could not be searched';
    if (_fresh && _found!.building) return 'Older sessions are still being read';
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final fit = _fit, rows = _rows(fit), note = _note(fit, rows);
    final can = rows.where(_can).toList(), at = _at < can.length ? can[_at] : null;
    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            excludeFromSemantics: true,
            onTap: _leave,
          ),
        ),
        Align(
          alignment: const Alignment(0, -.55),
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 520),
              child: CallbackShortcuts(
                bindings: {
                  const SingleActivator(LogicalKeyboardKey.escape): _leave,
                  const SingleActivator(LogicalKeyboardKey.arrowDown): () => _by(1),
                  const SingleActivator(LogicalKeyboardKey.arrowUp): () => _by(-1),
                  const SingleActivator(LogicalKeyboardKey.enter): () {
                    final composing = _words.value.composing;
                    if (composing.isValid && !composing.isCollapsed) return;
                    // What is chosen by now: a key before it may not have been drawn yet.
                    final can = _rows(_fit).where(_can);
                    if (can.elementAtOrNull(_at) case final r?) _go(r);
                  },
                },
                child: FocusScope(
                  child: Semantics(
                    scopesRoute: true,
                    explicitChildNodes: true,
                    label: 'Search',
                    child: Surface(
                      c.overlay,
                      radius: AxRadius.card,
                      child: Padding(
                        padding: const EdgeInsets.all(6),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            AxField(
                              label: 'Search',
                              placeholder: widget.among,
                              controller: _words,
                              focusNode: _focus,
                              leading: AxGlyph(AxIcon.search, color: c.ink3),
                            ),
                            const SizedBox(height: 6),
                            Flexible(
                              child: ConstrainedBox(
                                constraints: const BoxConstraints(maxHeight: _row * 12),
                                child: ListView.builder(
                                  controller: _scroll,
                                  shrinkWrap: true,
                                  itemCount: rows.length,
                                  itemExtentBuilder: (i, _) =>
                                      i < rows.length ? _height(rows[i]) : null,
                                  itemBuilder: (context, i) => switch (rows[i]) {
                                    _Go(:final found) => _line(t, rows[i], found, rows[i] == at),
                                    _Rest(:final n) => _line(
                                      t,
                                      rows[i],
                                      Found('Show $n more', () {}, icon: AxIcon.more),
                                      rows[i] == at,
                                    ),
                                    _Heading() => _heading(t),
                                    _Said(:final hit) => _said(t, rows[i], hit, rows[i] == at),
                                  },
                                ),
                              ),
                            ),
                            if (note != null)
                              Padding(
                                padding: const EdgeInsets.fromLTRB(10, 6, 10, 4),
                                child: Semantics(
                                  liveRegion: true,
                                  child: Text(note, style: t.type.small.ink(c.ink3)),
                                ),
                              ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _heading(AxTheme t) => Semantics(
    header: true,
    child: Padding(
      padding: const EdgeInsets.fromLTRB(10, 0, 10, 4),
      child: Align(
        alignment: Alignment.bottomLeft,
        child: Text('Said', style: t.type.smallStrong.ink(t.colors.ink2)),
      ),
    ),
  );

  /// The session and when, and under it who said what.
  Widget _said(AxTheme t, _Row row, FoundSession h, bool at) {
    final c = t.colors, p = h.said!, can = _can(row);
    final title = oneLine(h.title, 80), by = p.by.isEmpty ? 'You' : oneLine(literal(p.by), 40);
    final age = ago(h.at ~/ 1000, DateTime.now());
    final folder = h.workspace == null ? null : folderName(h.workspace!);
    // The words in question are what is dark; while others are looked for, nothing is.
    final quiet = t.type.label.ink(c.ink3), strong = t.type.labelStrong.ink(can ? c.ink1 : c.ink3);
    return Pressable(
      label: title,
      hint: '$by${age.isEmpty ? '' : ', $age'}: ${literal(p.snippet)}',
      selected: at,
      onPressed: can ? () => _go(row) : null,
      builder: (context, s) => _ground(
        t,
        at,
        s.hovered,
        Column(
          mainAxisAlignment: MainAxisAlignment.center,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                SizedBox(
                  width: 24,
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: AxGlyph(AxIcon.chat, color: c.ink3),
                  ),
                ),
                Expanded(
                  child: Text.rich(
                    TextSpan(
                      children: [
                        TextSpan(text: title),
                        if (folder != null) TextSpan(text: '   $folder', style: quiet),
                      ],
                    ),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.ui.ink(can ? c.ink1 : c.ink3),
                  ),
                ),
                const SizedBox(width: 10),
                Text(age, style: t.type.small.ink(c.ink3)),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(left: 24, top: 2),
              child: Text.rich(
                TextSpan(
                  children: [
                    TextSpan(text: '$by   ', style: t.type.label.ink(can ? c.ink2 : c.ink3)),
                    ..._marked(p, quiet, strong),
                  ],
                ),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ],
        ),
      ),
    );
  }

  /// From a little before the first of the words, or they would stand beyond the end of the line.
  static Iterable<TextSpan> _marked(FoundSaid p, TextStyle quiet, TextStyle strong) sync* {
    const before = 24;
    final s = p.snippet, first = p.marks.firstOrNull?.$1 ?? 0;
    var at = 0;
    if (first > before) {
      final space = s.indexOf(' ', first - before);
      at = space >= 0 && space < first ? space + 1 : first;
      yield TextSpan(text: '…', style: quiet);
    }
    for (final (from, to) in p.marks) {
      if (from > at) yield TextSpan(text: literal(s.substring(at, from)), style: quiet);
      yield TextSpan(text: literal(s.substring(from, to)), style: strong);
      at = to;
    }
    yield TextSpan(text: literal(s.substring(at)), style: quiet);
  }

  Widget _ground(AxTheme t, bool at, bool hovered, Widget child) => DecoratedBox(
    decoration: BoxDecoration(
      color: at
          ? t.colors.selected
          : hovered
          ? t.colors.hover
          : null,
      borderRadius: BorderRadius.circular(AxRadius.key),
    ),
    child: Padding(padding: const EdgeInsets.symmetric(horizontal: 10), child: child),
  );

  Widget _line(AxTheme t, _Row row, Found f, bool at) {
    final c = t.colors;
    return Pressable(
      label: f.label,
      hint: f.detail,
      selected: at,
      onPressed: () => _go(row),
      builder: (context, s) => _ground(
        t,
        at,
        s.hovered,
        Row(
          children: [
            SizedBox(
              width: 24,
              child: Align(
                alignment: Alignment.centerLeft,
                child: f.mark == null
                    ? AxGlyph(f.icon ?? AxIcon.chat, color: c.ink3)
                    : AxServiceMark(f.mark!, size: 14),
              ),
            ),
            Expanded(
              child: Text.rich(
                TextSpan(
                  children: [
                    TextSpan(text: f.label),
                    if (f.detail case final d?)
                      TextSpan(text: '   $d', style: t.type.label.ink(c.ink3)),
                  ],
                ),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: t.type.ui,
              ),
            ),
            const SizedBox(width: 10),
            if (f.keys case final k?) Text(k, style: t.type.small.ink(c.ink3)),
          ],
        ),
      ),
    );
  }
}
