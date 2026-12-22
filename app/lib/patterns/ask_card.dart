import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/press.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';

/// One thing an agent wants to know, as it is shown.
class AskView {
  const AskView(
    this.id,
    this.text,
    this.options, {
    this.head = '',
    this.many = false,
    this.own = true,
  });
  final String id, text, head;

  /// Each by its id: what it is called, and what more is said of it.
  final List<(String, String, String)> options;
  final bool many, own;
}

/// What has been chosen of one [AskView] so far. It outlives the card.
class AskDraft {
  final options = <String>{};
  final words = TextEditingController();

  /// The own words are the answer, or part of it. Written and not chosen, they stay.
  bool own = false;
  String get said => own ? words.text.trim() : '';
  bool get answered => options.isNotEmpty || said.isNotEmpty;
}

/// What has been chosen of a whole question, and which part of it is shown.
class AskDrafts {
  AskDrafts(int parts) : all = [for (var i = 0; i < parts; i++) AskDraft()];
  final List<AskDraft> all;
  int at = 0;
  bool get answered => all.every((d) => d.answered);
  bool get begun => all.any((d) => d.answered);
  void dispose() {
    for (final d in all) {
      d.words.dispose();
    }
  }
}

/// What an agent wants to know. It is drawn unlike a [RequestBar]: nothing is allowed here, so it has
/// no lamp, no command in a block and no key that allows. One thing at a time; it never takes the
/// keyboard from where somebody writes. With the keyboard in it, a digit chooses, the arrows go from
/// one to the next, Space chooses and Enter goes on.
class AskCard extends StatefulWidget {
  const AskCard({
    required this.agent,
    required this.asks,
    required this.draft,
    required this.onAnswer,
    required this.onDismiss,
    super.key,
    this.room = maxHeight,
    this.waiting = 0,
  });
  final String agent;
  final List<AskView> asks;
  final AskDrafts draft;
  final VoidCallback onAnswer, onDismiss;

  /// How high what is asked may be, if that is less than [maxHeight].
  final double room;

  /// How many others wait after it.
  final int waiting;
  static const maxHeight = 340.0;
  @override
  State<AskCard> createState() => _AskCardState();
}

class _AskCardState extends State<AskCard> {
  /// Room for the ring around what has the keyboard, which what scrolls would cut off. All of the
  /// card stands in as far.
  static const _ring = 3.0;

  final _words = FocusNode(debugLabel: 'own words');
  final _keys = <FocusNode>[];

  AskView get _ask => widget.asks[widget.draft.at];
  AskDraft get _d => widget.draft.all[widget.draft.at];
  bool get _last => widget.draft.at == widget.asks.length - 1;

  /// Enter that was pressed for what was there before is not an answer to this.
  bool _settled = false;
  Timer? _settling;

  @override
  void initState() {
    super.initState();
    _settling = Timer(AxMotion.settle, () => _settled = true);
    // Only if the keyboard is nowhere: who writes, writes on.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final now = FocusManager.instance.primaryFocus;
      if (mounted && (now == null || now is FocusScopeNode)) _to(0);
    });
  }

  @override
  void dispose() {
    _settling?.cancel();
    _words.dispose();
    for (final k in _keys) {
      k.dispose();
    }
    super.dispose();
  }

  /// The place of an option in the round of the arrows. The own words are the last.
  FocusNode _node(int i) {
    while (_keys.length <= i) {
      final n = _keys.length;
      _keys.add(FocusNode(debugLabel: 'option $n', onKeyEvent: (_, e) => _key(n, e)));
    }
    return _keys[i];
  }

  void _to(int i) {
    final all = _ask.options.length + (_ask.own ? 1 : 0);
    if (all == 0) return;
    final n = i % all;
    (n < _ask.options.length ? _node(n) : _words).requestFocus();
  }

  KeyEventResult _key(int at, KeyEvent e) {
    if (e is KeyUpEvent) return KeyEventResult.ignored;
    final keys = HardwareKeyboard.instance;
    if (keys.isControlPressed || keys.isMetaPressed || keys.isAltPressed) {
      return KeyEventResult.ignored;
    }
    final k = e.logicalKey;
    if (k == LogicalKeyboardKey.arrowDown) {
      _to(at + 1);
    } else if (k == LogicalKeyboardKey.arrowUp) {
      _to(at - 1);
    } else if (k == LogicalKeyboardKey.enter || k == LogicalKeyboardKey.numpadEnter) {
      if (e is KeyRepeatEvent) return KeyEventResult.handled;
      _d.answered ? _on() : _choose(_ask.options[at].$1);
    } else {
      final digit = e.character == null ? null : int.tryParse(e.character!);
      if (digit == null || digit < 1) return KeyEventResult.ignored;
      if (digit <= _ask.options.length) {
        _choose(_ask.options[digit - 1].$1);
        _to(digit - 1);
      } else if (_ask.own && digit == _ask.options.length + 1) {
        _words.requestFocus();
      }
    }
    return KeyEventResult.handled;
  }

  void _choose(String id) => setState(() {
    final d = _d;
    if (_ask.many) {
      d.options.contains(id) ? d.options.remove(id) : d.options.add(id);
      return;
    }
    d
      ..own = false
      ..options.clear()
      ..options.add(id);
  });

  void _write(String text) => setState(() {
    final d = _d..own = text.trim().isNotEmpty;
    if (d.own && !_ask.many) d.options.clear();
  });

  void _own() {
    setState(() {
      final d = _d;
      if (_ask.many) {
        d.own = !d.own && d.words.text.trim().isNotEmpty;
      } else {
        d
          ..own = d.words.text.trim().isNotEmpty
          ..options.clear();
      }
    });
    _words.requestFocus();
  }

  void _step(int d) {
    final keyboard = _words.hasFocus || _keys.any((k) => k.hasFocus);
    setState(() => widget.draft.at += d);
    if (keyboard) WidgetsBinding.instance.addPostFrameCallback((_) => mounted ? _to(0) : null);
  }

  void _on() {
    if (!_settled || !_d.answered) return;
    if (!_last) return _step(1);
    if (widget.draft.answered) return widget.onAnswer();
    // Something before it was undone since.
    _step(widget.draft.all.indexWhere((d) => !d.answered) - widget.draft.at);
  }

  void _enter() {
    // While an input method is composing, Enter is its own.
    final composing = _d.words.value.composing;
    if (composing.isValid && !composing.isCollapsed) return;
    _on();
  }

  Widget _option(BuildContext context, int i) {
    final t = Ax.of(context), c = t.colors;
    final (id, label, detail) = _ask.options[i];
    final on = _d.options.contains(id);
    final name = literal(label), more = literal(detail), first = t.type.uiMedium;
    return Pressable(
      key: ValueKey((_ask.id, id)),
      label: more.isEmpty ? name : '$name: $more',
      hint: i < 9 ? 'key ${i + 1}' : null,
      button: false,
      checked: on,
      focusNode: _node(i),
      onPressed: () => _choose(id),
      builder: (context, s) => Ground(
        on
            ? c.selected
            : s.hovered
            ? c.hover
            : null,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: AxSpace.row, vertical: 7),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              // Beside the first line, however large the words are.
              SizedBox(
                height: MediaQuery.textScalerOf(context).scale(first.fontSize! * first.height!),
                child: Center(
                  child: AskTick(on: on, round: !_ask.many, hovered: s.hovered),
                ),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(name, style: first),
                    if (more.isNotEmpty) Text(more, style: t.type.label.ink(c.ink2)),
                  ],
                ),
              ),
              if (i < 9) ...[
                const SizedBox(width: 10),
                Text('${i + 1}', style: t.type.small.ink(c.ink3)),
              ],
            ],
          ),
        ),
      ),
    );
  }

  Widget _field(BuildContext context) {
    final alone = _ask.options.isEmpty;
    final field = CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.enter, includeRepeats: false): _enter,
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => _to(_ask.options.length - 1),
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => _to(0),
      },
      child: AxField(
        key: ValueKey((_ask.id, 'own')),
        label: 'Answer in your own words',
        placeholder: alone ? 'Your answer' : 'Something else, in your own words',
        controller: _d.words,
        focusNode: _words,
        sunken: true,
        onChanged: _write,
      ),
    );
    if (alone) return field;
    return Padding(
      padding: const EdgeInsets.fromLTRB(AxSpace.row, 6, 0, 0),
      child: Row(
        children: [
          Pressable(
            label: 'Your own words',
            button: false,
            checked: _d.said.isNotEmpty,
            radius: _ask.many ? AxRadius.tick : 9,
            onPressed: _own,
            builder: (context, s) =>
                AskTick(on: _d.said.isNotEmpty, round: !_ask.many, hovered: s.hovered),
          ),
          const SizedBox(width: 10),
          Expanded(child: field),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, ask = _ask;
    final agent = oneLine(literal(widget.agent), 60);
    final several = widget.asks.length > 1;
    final head = Row(
      children: [
        AxGlyph(AxIcon.chat, color: c.ink2),
        const SizedBox(width: 9),
        Expanded(
          child: Text(
            '$agent wants to know',
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: t.type.label.ink(c.ink2),
          ),
        ),
        if (widget.waiting > 0) ...[
          const SizedBox(width: 12),
          Text('${widget.waiting} more waiting', style: t.type.small.ink(c.ink3)),
        ],
        if (several) ...[
          const SizedBox(width: 12),
          Text('${widget.draft.at + 1} of ${widget.asks.length}', style: t.type.small.ink(c.ink3)),
        ],
      ],
    );
    final body = ConstrainedBox(
      constraints: BoxConstraints(maxHeight: math.min(AskCard.maxHeight, widget.room)),
      child: AxScrolls(
        // Another thing that is asked begins at its beginning.
        key: ValueKey(ask.id),
        ground: c.plate.fill,
        padding: const EdgeInsets.all(_ring),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            if (ask.head.isNotEmpty) Text(literal(ask.head), style: t.type.smallStrong.ink(c.ink3)),
            Text(literal(ask.text), style: t.type.uiStrong),
            if (ask.many)
              Padding(
                padding: const EdgeInsets.only(top: 2),
                child: Text('Choose any that fit.', style: t.type.small.ink(c.ink3)),
              ),
            const SizedBox(height: 8),
            for (var i = 0; i < ask.options.length; i++) ...[
              if (i > 0) const SizedBox(height: 2),
              _option(context, i),
            ],
            if (ask.own) _field(context),
          ],
        ),
      ),
    );
    final keys = Row(
      children: [
        AxButton(label: 'Dismiss', tone: AxTone.quiet, onPressed: widget.onDismiss),
        const Spacer(),
        if (widget.draft.at > 0) ...[
          AxButton(label: 'Back', onPressed: () => _step(-1)),
          const SizedBox(width: 6),
        ],
        AxButton(
          label: _last ? 'Answer' : 'Next',
          tone: AxTone.primary,
          onPressed: _d.answered ? _on : null,
        ),
      ],
    );
    return Semantics(
      container: true,
      liveRegion: true,
      explicitChildNodes: true,
      label: '$agent wants to know something',
      child: Settle(
        stamp: (widget.key, widget.draft.at),
        fresh: true,
        child: Surface(
          c.plate,
          radius: AxRadius.card,
          child: Padding(
            padding: const EdgeInsets.all(AxSpace.card),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: _ring),
                  child: head,
                ),
                const SizedBox(height: 7),
                body,
                const SizedBox(height: 10),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: _ring),
                  child: FocusTraversalGroup(child: keys),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// One of several, or any of them: a dot in a ring, or a check in a box.
class AskTick extends StatelessWidget {
  const AskTick({required this.on, required this.round, super.key, this.hovered = false});
  final bool on, round, hovered;
  @override
  Widget build(BuildContext context) {
    final c = Ax.of(context).colors;
    final radius = round ? 8.5 : AxRadius.tick;
    return SizedBox.square(
      dimension: 17,
      child: on
          ? Surface(
              c.primary,
              radius: radius,
              child: Center(
                child: round
                    ? SizedBox.square(
                        dimension: 7,
                        child: DecoratedBox(
                          decoration: BoxDecoration(color: c.onPrimary, shape: BoxShape.circle),
                        ),
                      )
                    : AxGlyph(AxIcon.check, color: c.onPrimary),
              ),
            )
          : DecoratedBox(
              decoration: BoxDecoration(
                color: c.track.fill,
                border: Border.all(color: hovered ? c.ink2 : c.idle),
                borderRadius: BorderRadius.circular(radius),
              ),
            ),
    );
  }
}
