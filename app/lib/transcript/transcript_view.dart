import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/proto.dart';
import '../host/session_model.dart';
import '../patterns/attached.dart';
import '../patterns/highlight.dart';
import '../patterns/languages.dart';
import '../patterns/transcript_parts.dart';
import '../ui/commands.dart';
import '../ui/controls.dart';
import '../ui/editable.dart';
import '../ui/icons.dart';
import '../ui/press.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'afterwards.dart';
import 'asked.dart';
import 'inline.dart';
import 'links.dart';
import 'markdown.dart';
import 'safe_text.dart';
import 'taking.dart';

export '../patterns/attached.dart' show bytesOf;

/// A row: one closed block, or the end of a passage: its last blocks and the work that followed it.
class TranscriptRow {
  TranscriptRow.block(ItemModel this.item, this.index)
    : work = const [],
      from = 0,
      to = 0,
      isEnd = false;
  TranscriptRow.end(this.item, this.index, this.work, this.from, this.to) : isEnd = true;

  /// The passage; null for work that nothing was said before.
  final ItemModel? item;

  /// Which block; for an end, the first block it shows.
  final int index;

  /// The work, from [from] to [to].
  final List<ItemModel> work;
  final int from;
  int to;
  final bool isEnd;

  /// Its place in the transcript. Rows are only inserted near the end, so few ever change it.
  int ordinal = 0;
}

/// A passage and the work up to the next one.
class _Group {
  _Group(this.item, this.first);
  final ItemModel? item;
  final List<ItemModel> work = [];
  int first;
  List<TranscriptRow> rows = [];
  (int, int, bool, int) seen = (-1, -1, false, -1);
  bool get open => (item?.open ?? false) || work.any((w) => w.open);
}

/// The rows of one agent's transcript. Growing costs what grew.
class TranscriptRows {
  TranscriptRows(this.agent) {
    sync();
  }
  final AgentModel agent;
  final List<TranscriptRow> rows = [];
  int _items = 0;
  int _gone = 0;
  final List<_Group> _live = [];

  /// How many blocks stand beside the work they led to, and how much work stands in one row.
  static const beside = 6, together = 30;

  /// The items whose rows may still change.
  Set<ItemModel> get live => {
    for (final g in _live) ...[
      if (g.item case final i? when i.open) i,
      ...g.work.where((w) => w.open),
    ],
  };

  /// Where the last [sync] began to change the rows.
  int changedFrom = 0;

  /// Adds what is new. True if anything must be built again.
  bool sync() {
    changedFrom = rows.length;
    // Something that was shown stands elsewhere now. Rare: it takes a break between saying that
    // somebody spoke and saying that it was not heard.
    if (agent.gone != _gone) {
      _gone = agent.gone;
      _items = changedFrom = 0;
      rows.clear();
      _live.clear();
      _was = true;
    }
    while (_items < agent.items.length) {
      final i = agent.items[_items++];
      if (i.rich || _live.isEmpty) {
        // Settle what stands before, so that the new group knows where it begins.
        for (final g in _live) {
          _grow(g);
        }
        _live.add(_Group(i.rich ? i : null, rows.length));
      }
      if (!i.rich) _live.last.work.add(i);
    }
    var changed = false;
    for (final g in _live) {
      changed = _grow(g) || changed;
    }
    // The last group can still be given work.
    if (_live.length > 1) {
      final last = _live.last;
      _live.removeWhere((g) => !identical(g, last) && !g.open);
    }
    final dirty = _dirty();
    return changed || dirty;
  }

  bool _was = false;
  bool _dirty() {
    final d = _was;
    _was = false;
    return d;
  }

  bool _grow(_Group g) {
    final i = g.item;
    final closed = i?.doc.closed.length ?? 0, open = i?.open ?? false;
    final sig = (closed, i?.doc.revision ?? 0, open, g.work.length);
    if (sig == g.seen) return false;
    final replaced = g.seen.$2 != sig.$2;
    g.seen = sig;
    final keep = g.work.isEmpty ? closed : (closed > beside ? closed - beside : 0);
    final old = g.rows;
    final next = <TranscriptRow>[];
    for (var k = 0; k < keep; k++) {
      final same = !replaced && k < old.length && !old[k].isEnd && old[k].index == k;
      next.add(same ? old[k] : TranscriptRow.block(i!, k));
    }
    if (open || g.work.isNotEmpty) {
      for (var f = 0; f == 0 || f < g.work.length; f += together) {
        final to = f + together < g.work.length ? f + together : g.work.length;
        final at = f == 0 ? keep : closed;
        final o = old
            .where((r) => r.isEnd && r.from == f && r.index == at && identical(r.work, g.work))
            .firstOrNull;
        if (o != null && !replaced) {
          next.add(o..to = to);
        } else {
          next.add(TranscriptRow.end(i, at, g.work, f, to));
        }
      }
    }
    var same = 0;
    while (same < old.length && same < next.length && identical(old[same], next[same])) {
      same++;
    }
    if (g.first + same < changedFrom) changedFrom = g.first + same;
    rows.replaceRange(g.first + same, g.first + old.length, next.sublist(same));
    for (var k = g.first + same; k < rows.length; k++) {
      rows[k].ordinal = k;
    }
    final shift = next.length - old.length;
    if (shift != 0) {
      for (var k = _live.indexOf(g) + 1; k < _live.length; k++) {
        _live[k].first += shift;
      }
    }
    g.rows = next;
    _was = true;
    return true;
  }
}

/// An agent's transcript. Only what is visible exists as widgets; closed blocks never rebuild; the
/// block being written rebuilds alone, at most once per frame. What is being read stays where it is;
/// at the end, the view follows.
class TranscriptView extends StatefulWidget {
  const TranscriptView(
    this.agent, {
    super.key,
    this.onLink,
    this.onQuote,
    this.takes = false,
    this.after,
    this.foot,
  });
  final AgentModel agent;

  /// Stands under how its last run ended.
  final Widget? after;

  /// What stands after everything else, and scrolls with it.
  final Widget? foot;

  /// What was said can be copied whole, and quoted if somebody takes it.
  final bool takes;
  final void Function(String quote)? onQuote;
  final void Function(String url)? onLink;
  @override
  State<TranscriptView> createState() => TranscriptViewState();
}

class TranscriptViewState extends State<TranscriptView> {
  /// Changes when the origin is moved outright, so that nothing laid out from the old one is kept.
  int _epoch = 0;
  Key get _center => ValueKey(('now', _epoch));
  late final _end = _EndController(() => _atEnd && _pressed == 0, _settle);

  /// Pointers held down on it: text being chosen is not moved from under the pointer.
  int _pressed = 0;
  ScrollController get scroll => _end;
  late TranscriptRows _rows;

  /// Rows before this one lie above the scroll view's origin: what happens after them cannot move
  /// them, and what is above is built only when someone goes there.
  int _pivot = 0;

  /// How many rows surely fill the viewport.
  int _ahead = 80;
  double _width = 0;
  final _listening = <ItemModel>{};
  final _focus = FocusNode(debugLabel: 'transcript');
  bool _atEnd = true;

  /// What is selected now.
  String _selected = '';

  String get _whose => '${oneLine(widget.agent.name, 60)}, an agent';
  void _quote(ItemModel i) => widget.onQuote?.call(
    quoted(
      i.kind != ItemKind.prompt
          ? _whose
          : i.name.isEmpty
          ? 'what I said'
          : '${i.name}, an agent',
      i.source,
    ),
  );

  /// What has been opened by hand, kept here so that a row can be rebuilt without losing it.
  final _opened = <ItemModel>{};

  @override
  void initState() {
    super.initState();
    _open();
    scroll.addListener(_scrolled);
  }

  /// A fling still going would go on from where it was, in a view whose origin has moved.
  void _rest() {
    if (scroll.hasClients) (scroll.position as _EndPosition).goIdle();
  }

  void _open() {
    _rest();
    _rows = TranscriptRows(widget.agent);
    showsIn(widget.agent, this);
    _asked = null;
    _said = '';
    widget.agent.addListener(_changed);
    _listen();
    _atEnd = true;
    _opened.clear();
    _pivot = _fromEnd();
  }

  int _fromEnd() {
    final n = _rows.rows.length;
    return n > _ahead ? n - _ahead : 0;
  }

  void _close(AgentModel a) {
    _unmark?.cancel();
    showsIn(a, null, was: this);
    a.removeListener(_changed);
    for (final i in _listening) {
      i.removeListener(_changed);
    }
    _listening.clear();
  }

  @override
  void didUpdateWidget(TranscriptView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.agent, widget.agent)) {
      _close(oldWidget.agent);
      _open();
    }
  }

  @override
  void dispose() {
    _close(widget.agent);
    scroll
      ..removeListener(_scrolled)
      ..dispose();
    _focus.dispose();
    super.dispose();
  }

  /// Follows every item that can still change, wherever it stands.
  void _listen() {
    final open = _rows.live;
    for (final i in _listening.difference(open)) {
      i.removeListener(_changed);
    }
    for (final i in open.difference(_listening)) {
      i.addListener(_changed);
    }
    _listening
      ..clear()
      ..addAll(open);
  }

  void _changed() {
    final held = _atEnd ? null : _firstVisible();
    if (_rows.sync()) {
      // A view that coasts keeps its origin: it is on a course that was set from there. What grows
      // after the origin moves nothing.
      if (!_end.coasting || _rows.changedFrom < _pivot) _hold(held);
      setState(() {});
    }
    _listen();
  }

  /// The first row in view and where its top is, from the last layout.
  /// With [of], where that one is, if it is in view.
  (TranscriptRow, double)? _firstVisible([TranscriptRow? of]) {
    final view = context.findRenderObject();
    if (view is! RenderBox || !view.hasSize) return null;
    (TranscriptRow, double)? best;
    void visit(RenderObject o) {
      if (o is RenderMetaData && o.metaData is TranscriptRow) {
        if (!o.hasSize || !o.attached || of != null && !identical(o.metaData, of)) return;
        final y = o.localToGlobal(Offset.zero, ancestor: view).dy;
        if (y + o.size.height > 0 && y < view.size.height && (best == null || y < best!.$2)) {
          best = (o.metaData as TranscriptRow, y);
        }
        return;
      }
      o.visitChildrenForSemantics(visit);
    }

    view.visitChildrenForSemantics(visit);
    return best;
  }

  /// Puts [held] back where it was: it becomes the origin, so nothing above can push it.
  void _hold((TranscriptRow, double)? held) {
    if (held == null || !scroll.hasClients) return;
    final (row, y) = held;
    final rows = _rows.rows;
    var at = row.ordinal;
    if (at >= rows.length || !identical(rows[at], row)) {
      // It was replaced; its successor stands at the same place of the same item.
      at = rows.indexWhere(
        (r) =>
            identical(r.item, row.item) &&
            (r.index == row.index || (r.isEnd && r.index <= row.index) || r.index > row.index),
      );
      if (at < 0) return;
    }
    final now = rows[at];
    // Its block is inside the end now, below those that went in with it.
    _within = now.isEnd && !row.isEnd && now.index < row.index
        ? (now, (row.item, row.index))
        : null;
    _pivot = at;
    _end.shiftTo(-y);
  }

  /// A row that was read and is now part of an end row, and the block of it.
  (TranscriptRow, (ItemModel?, int))? _within;

  /// How far the block in [_within] stands below the top of its row, once that is laid out: the view
  /// moves by as much in the same layout, so no frame shows it elsewhere.
  double _settle() {
    final w = _within;
    _within = null;
    final view = w == null || !mounted ? null : context.findRenderObject();
    if (w == null || view == null) return 0;
    RenderBox? find(RenderObject o, bool Function(Object?) wanted) {
      RenderBox? found;
      void visit(RenderObject o) {
        if (found != null) return;
        if (o is RenderMetaData && wanted(o.metaData)) {
          found = o;
          return;
        }
        o.visitChildren(visit);
      }

      o.visitChildren(visit);
      return found;
    }

    final row = find(view, (m) => identical(m, w.$1));
    final block = row == null ? null : find(row, (m) => m == w.$2);
    if (row == null || block == null || !row.hasSize || !block.hasSize) return 0;
    return block.localToGlobal(Offset.zero, ancestor: row).dy;
  }

  /// What was pressed stays where it is: someone who opens an output is reading, and the end is not
  /// followed over it.
  /// What was searched for and is gone to.
  TranscriptRow? _found;

  /// The prompt that was gone to last, and how it is said to who does not see it.
  ItemModel? _asked;
  String _said = '';
  Timer? _unmark;

  /// Goes to what was asked before, or with 1 after, what is read now. After the newest is the end,
  /// and it is followed again.
  void prompt(int by) {
    final all = promptsIn(_rows.rows);
    if (all.isEmpty) return;
    final (before, after) = _around(all);
    final to = by < 0 ? before : after;
    if (to >= all.length) {
      if (_atEnd) return;
      toEnd();
      setState(() => _said = 'The end');
      return;
    }
    _goTo(all, to < 0 ? 0 : to);
  }

  /// Goes to one that was chosen.
  void goTo(ItemModel i) {
    final all = promptsIn(_rows.rows), at = all.indexWhere((a) => identical(a.$1, i));
    if (at >= 0) _goTo(all, at);
  }

  /// Goes to a part of what was said and points to it for a moment. False: it has no place here.
  bool goToPart(ItemModel i, int part) {
    if (!_rows.rows.any((r) => identical(r.item, i))) return false;
    mark(i, part);
    setState(() => _said = 'What was found');
    _unmark = Timer(AxMotion.pointed, () => mark(null, 0));
    return true;
  }

  void _goTo(List<(ItemModel, TranscriptRow)> all, int at) {
    final i = all[at].$1;
    mark(i, 0);
    setState(() {
      _asked = i;
      _said = 'Prompt ${at + 1} of ${all.length}';
    });
    _unmark = Timer(AxMotion.pointed, () => mark(null, 0));
  }

  /// The prompts before and after what is read: the one that was gone to, while it is in view, or
  /// else what stands first in it.
  (int, int) _around(List<(ItemModel, TranscriptRow)> all) {
    final at = all.indexWhere((a) => identical(a.$1, _asked));
    if (at >= 0 && (_firstVisible(all[at].$2)?.$2 ?? -1) >= 0) return (at - 1, at + 1);
    final first = _atEnd ? null : _firstVisible();
    if (first == null) return (all.length - 1, all.length);
    final (row, y) = first;
    final after = all.indexWhere((a) => a.$2.ordinal > row.ordinal);
    return (
      // One that is cut off above is gone back to.
      all.lastIndexWhere((a) => a.$2.ordinal < row.ordinal || identical(a.$2, row) && y < 0),
      after < 0 ? all.length : after,
    );
  }

  /// Goes to a part of an item and marks it; with null marks nothing.
  void mark(ItemModel? i, int part) {
    _unmark?.cancel();
    if (i == null) {
      if (_found != null) setState(() => _found = null);
      return;
    }
    final row = _rows.rows.where((r) {
      if (!i.rich) {
        final k = r.isEnd ? r.work.indexWhere((w) => identical(w, i)) : -1;
        return k >= r.from && k < r.to && k >= 0;
      }
      if (!identical(r.item, i)) return false;
      return r.isEnd ? r.from == 0 && part >= r.index : r.index == part;
    }).firstOrNull;
    if (row == null) return;
    setState(() {
      _found = row;
      if (!i.rich) _opened.add(i);
      _atEnd = false;
      _epoch++;
      // Clear of where it is searched from.
      _hold((row, 64));
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && scroll.hasClients) _scrolled();
    });
  }

  void _toggle(ItemModel i) {
    final held = _firstVisible();
    setState(() {
      if (!_opened.remove(i)) _opened.add(i);
      _atEnd = false;
      _hold(held);
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && scroll.hasClients) _scrolled();
    });
  }

  void _scrolled() {
    final p = scroll.position;
    final end = p.pixels >= p.maxScrollExtent - 4;
    if (end != _atEnd) setState(() => _atEnd = end);
  }

  /// Both ends are reached by moving the origin, not by laying out everything between.
  void toStart() => setState(() {
    _rest();
    _epoch++;
    _pivot = 0;
    _atEnd = false;
    scroll.position.correctPixels(0);
  });

  void toEnd() => setState(() {
    _rest();
    _asked = null;
    _epoch++;
    _pivot = _fromEnd();
    _atEnd = true;
  });

  void _by(double viewports) {
    final p = scroll.position;
    scroll.jumpTo(
      (p.pixels + viewports * p.viewportDimension).clamp(p.minScrollExtent, p.maxScrollExtent),
    );
  }

  @override
  Widget build(BuildContext context) => OnCommand(
    Command.askedBefore,
    () => prompt(-1),
    child: OnCommand(Command.askedNext, () => prompt(1), child: _sized(context)),
  );

  Widget _sized(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final ahead = box.maxHeight.isFinite ? (box.maxHeight / 18).ceil() + 24 : 80;
      if (ahead > _ahead) {
        _ahead = ahead;
        if (_atEnd) _pivot = _fromEnd();
      }
      if (box.maxWidth != _width) {
        if (_width > 0 && !_atEnd) _hold(_firstVisible());
        _width = box.maxWidth;
      }
      return _view(context);
    },
  );

  Widget _view(BuildContext context) {
    final rows = _rows.rows, n = rows.length;
    if (_pivot > n) _pivot = n;
    Widget row(int k) => KeyedSubtree(
      key: ObjectKey(rows[k]),
      child: MetaData(
        metaData: rows[k],
        child: Padding(
          // Clear of where what scrolls goes out of sight.
          padding: EdgeInsets.only(top: k == 0 ? 16 : 0),
          child: _Marked(
            identical(rows[k], _found) ||
                // Of a prompt that was gone to, the whole tile.
                (_unmark?.isActive ?? false) && identical(rows[k].item, _asked),
            tile: rows[k].item?.kind == ItemKind.prompt && !rows[k].isEnd,
            child: _RowView(
              rows,
              k,
              onLink: widget.onLink,
              opened: _opened.contains,
              onToggle: _toggle,
              takes: widget.takes,
              onQuote: widget.onQuote == null ? null : _quote,
            ),
          ),
        ),
      ),
    );
    int? find(Key k, int from, int step) {
      final r = (k as ObjectKey).value! as TranscriptRow;
      // A row that was replaced is not found at its place.
      if (r.ordinal >= n || !identical(rows[r.ordinal], r)) return null;
      final i = (r.ordinal - from) * step;
      return i < 0 ? null : i;
    }

    final a = widget.agent;
    final side = EdgeInsets.symmetric(horizontal: AxSpace.beside(_width));
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.pageDown): () => _by(.9),
        const SingleActivator(LogicalKeyboardKey.pageUp): () => _by(-.9),
        const SingleActivator(LogicalKeyboardKey.space): () => _by(.9),
        const SingleActivator(LogicalKeyboardKey.space, shift: true): () => _by(-.9),
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => _by(.08),
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => _by(-.08),
        const SingleActivator(LogicalKeyboardKey.home): toStart,
        const SingleActivator(LogicalKeyboardKey.end): toEnd,
        const SingleActivator(LogicalKeyboardKey.arrowUp, meta: true): toStart,
        const SingleActivator(LogicalKeyboardKey.arrowDown, meta: true): toEnd,
      },
      child: Semantics(
        container: true,
        explicitChildNodes: true,
        label: 'Transcript of ${a.name}',
        child: Stack(
          children: [
            Semantics(liveRegion: true, label: _said, child: const SizedBox.square(dimension: 1)),
            Positioned.fill(
              child: Listener(
                onPointerDown: (_) => _pressed++,
                onPointerUp: (_) => _pressed--,
                onPointerCancel: (_) => _pressed--,
                child: SelectableRegion(
                  focusNode: _focus,
                  selectionControls: axSelectionControls,
                  onSelectionChanged: (v) => _selected = v?.plainText ?? '',
                  contextMenuBuilder: (context, s) => AxContextMenu(
                    anchors: s.contextMenuAnchors,
                    items: [
                      ...s.contextMenuButtonItems,
                      if (widget.onQuote case final take? when _selected.trim().isNotEmpty)
                        ContextMenuButtonItem(
                          label: 'Quote',
                          onPressed: () {
                            // Whatever is selected here is of this agent's conversation.
                            take(quoted('the conversation with $_whose', _selected));
                            s.hideToolbar();
                          },
                        ),
                    ],
                  ),
                  child: CustomScrollView(
                    controller: scroll,
                    center: _center,
                    physics: const ClampingScrollPhysics(),
                    scrollCacheExtent: const ScrollCacheExtent.pixels(400),
                    slivers: [
                      SliverPadding(
                        key: ValueKey(('before', _epoch)),
                        padding: side,
                        sliver: SliverList.builder(
                          itemCount: _pivot,
                          itemBuilder: (_, i) => row(_pivot - 1 - i),
                          findChildIndexCallback: (k) => find(k, _pivot - 1, -1),
                        ),
                      ),
                      SliverPadding(
                        key: _center,
                        padding: side,
                        sliver: SliverList.builder(
                          itemCount: n - _pivot,
                          itemBuilder: (_, i) => row(_pivot + i),
                          findChildIndexCallback: (k) => find(k, _pivot, 1),
                        ),
                      ),
                      SliverPadding(
                        padding: side.copyWith(bottom: 28),
                        sliver: SliverToBoxAdapter(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              ListenableBuilder(
                                listenable: a,
                                builder: (context, _) => Column(
                                  crossAxisAlignment: CrossAxisAlignment.stretch,
                                  children: [_Ending(a), ?widget.after],
                                ),
                              ),
                              ?widget.foot,
                            ],
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            const Positioned(top: 0, left: 0, right: 0, child: Fade(up: true)),
            const Positioned(bottom: 0, left: 0, right: 0, child: Fade(up: false)),
            if (!_atEnd)
              Positioned(
                right: 20,
                bottom: 14,
                child: AxButton(label: 'Latest', icon: AxIcon.down, onPressed: toEnd),
              ),
          ],
        ),
      ),
    );
  }
}

/// Keeps to the end while [atEnd] says so, within the layout that moved it: no frame shows the place
/// before. A person's own scrolling is never overruled.
class _EndController extends ScrollController {
  _EndController(this.atEnd, this.settle);
  final bool Function() atEnd;

  /// How far the view is to move once laid out, because what was read moved within its row.
  final double Function() settle;

  /// After a fling, until it comes to rest.
  bool get coasting => hasClients && (position as _EndPosition).coasting;

  void shiftTo(double pixels) => (position as _EndPosition).shiftTo(pixels);

  @override
  ScrollPosition createScrollPosition(
    ScrollPhysics physics,
    ScrollContext context,
    ScrollPosition? oldPosition,
  ) => _EndPosition(atEnd, settle, physics: physics, context: context, oldPosition: oldPosition);
}

class _EndPosition extends ScrollPositionWithSingleContext {
  _EndPosition(
    this.atEnd,
    this.settle, {
    required super.physics,
    required super.context,
    super.oldPosition,
  });
  final bool Function() atEnd;
  final double Function() settle;
  bool get coasting => activity is BallisticScrollActivity;
  bool _gone = false;

  /// Puts the view elsewhere because its origin moved. If it coasts it goes on as fast as it went.
  void shiftTo(double pixels) {
    final v = coasting ? activity!.velocity : 0.0;
    if (v != 0) {
      goIdle();
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!_gone && activity is IdleScrollActivity) goBallistic(v);
      });
    }
    correctPixels(pixels);
  }

  @override
  void dispose() {
    _gone = true;
    super.dispose();
  }

  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) {
    final by = settle();
    if (by != 0 && hasPixels) {
      correctPixels(pixels + by);
      super.applyContentDimensions(minScrollExtent, maxScrollExtent);
      return false;
    }
    final follow = atEnd() && !isScrollingNotifier.value;
    if (follow && (!hasPixels || pixels != maxScrollExtent)) {
      correctPixels(maxScrollExtent);
      super.applyContentDimensions(minScrollExtent, maxScrollExtent);
      return false;
    }
    return super.applyContentDimensions(minScrollExtent, maxScrollExtent);
  }
}

/// How the run ended; if well, what it changed and what it ran after that.
class _Ending extends StatelessWidget {
  const _Ending(this.agent);
  final AgentModel agent;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final words = switch (agent.ended) {
      Outcome.failed => agent.error ?? 'The run failed.',
      Outcome.interrupted => 'Interrupted: the host stopped while this ran.',
      Outcome.cancelled => 'Stopped.',
      _ => null,
    };
    if (words == null) return AfterwardsLine(agent);
    final failed = agent.ended == Outcome.failed;
    return Padding(
      padding: const EdgeInsets.only(top: 14),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 22,
            height: 18,
            child: Align(
              alignment: Alignment.centerLeft,
              child: AxGlyph(AxIcon.warn, color: failed ? c.faultText : c.ink3),
            ),
          ),
          Expanded(child: Text(words, style: t.type.ui.ink(failed ? c.faultText : c.ink3))),
        ],
      ),
    );
  }
}

/// Reading width, and the width of what was asked.
const _measure = AxSpace.column, _asked = 600.0;

/// Where a search has come to. What stands on a [tile] has that marked, and nothing beside it.
class _Marked extends InheritedWidget {
  _Marked(this.on, {required Widget child, bool tile = false})
    : super(
        child: Builder(
          builder: (context) => DecoratedBox(
            decoration: BoxDecoration(
              color: on && !tile ? Ax.of(context).colors.selected : null,
              borderRadius: BorderRadius.circular(AxRadius.key),
            ),
            child: child,
          ),
        ),
      );
  final bool on;
  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Marked>()?.on ?? false;
  @override
  bool updateShouldNotify(_Marked old) => old.on != on;
}

final _views = Expando<BlockView>('block views');

class _RowView extends StatelessWidget {
  const _RowView(
    this.rows,
    this.at, {
    required this.opened,
    required this.onToggle,
    this.onLink,
    this.takes = false,
    this.onQuote,
  });
  final bool takes;
  final void Function(ItemModel)? onQuote;
  final List<TranscriptRow> rows;
  final int at;
  final bool Function(ItemModel) opened;
  final void Function(ItemModel) onToggle;
  final void Function(String url)? onLink;

  /// What is still being said is not all there yet.
  Widget _taken(ItemModel i, Widget w, {required bool stops}) => !takes || i.open
      ? w
      : Taking(
          text: () => i.source,
          onQuote: onQuote == null ? null : () => onQuote!(i),
          links: stops ? (root) => linksOf(i, root) : null,
          stops: stops,
          child: w,
        );

  @override
  Widget build(BuildContext context) {
    final r = rows[at], i = r.item;
    final before = at > 0 ? rows[at - 1] : null;
    final afterWork = before != null && before.work.isNotEmpty;
    if (i != null && !r.isEnd) {
      final d = i.doc, blocks = d.closed, b = blocks[r.index], at = r.index;
      final opens = at == 0, afterTool = opens && afterWork;
      final goesOn =
          (at + 1 < blocks.length && blocks[at + 1].continues) ||
          // Its next part may still be being written.
          (i.open && at + 1 == blocks.length && (d.tail.firstOrNull?.continues ?? false));
      final closes = !i.open && at + 1 == blocks.length && d.tail.isEmpty;
      // A closed block is built once: the rows around it are built again whenever one closes.
      final old = _views[b];
      final w =
          old != null &&
              old.voice == i.kind &&
              old.by == i.name &&
              old.opens == opens &&
              old.afterTool == afterTool &&
              old.goesOn == goesOn &&
              old.closes == closes &&
              old.wordless == i.wordless &&
              old.onLink == onLink
          ? old
          : _views[b] = BlockView(
              b,
              voice: i.kind,
              by: i.name,
              opens: opens,
              afterTool: afterTool,
              goesOn: goesOn,
              closes: closes,
              attached: i.attached,
              wordless: i.wordless,
              whole: () => wholeCode([...i.doc.closed, ...i.doc.tail], at),
              onLink: onLink,
            );
      return RepaintBoundary(child: _taken(i, w, stops: at == 0));
    }
    Widget prose() => i == null
        ? const SizedBox(width: double.infinity)
        : _taken(
            i,
            _Prose(i, r.index, after: afterWork, onLink: onLink),
            stops: r.index == 0,
          );

    if (r.work.isEmpty) {
      return RepaintBoundary(child: prose());
    }
    final first = r.from == 0;
    final top = at == 0
        ? 16.0
        : first
        ? 8.0
        : 0.0;
    final work = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (var k = r.from; k < r.to; k++)
          Padding(
            padding: EdgeInsets.only(top: k == r.from ? top : 0),
            child: RepaintBoundary(
              child: ListenableBuilder(
                key: ObjectKey(r.work[k]),
                listenable: r.work[k],
                builder: (_, _) => ToolRow(
                  r.work[k],
                  opened: opened(r.work[k]),
                  onToggle: () => onToggle(r.work[k]),
                ),
              ),
            ),
          ),
      ],
    );
    return RepaintBoundary(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [if (first) prose(), work],
      ),
    );
  }
}

/// The last blocks of a passage. While it is written, only the block being written builds again.
class _Prose extends StatefulWidget {
  const _Prose(this.item, this.from, {required this.after, this.onLink});
  final ItemModel item;
  final int from;

  /// After a run of tools.
  final bool after;
  final void Function(String url)? onLink;
  @override
  State<_Prose> createState() => _ProseState();
}

class _ProseState extends State<_Prose> {
  final _built = <int, BlockView>{};

  @override
  void didUpdateWidget(_Prose old) {
    super.didUpdateWidget(old);
    if (!identical(old.item, widget.item) ||
        old.from != widget.from ||
        old.after != widget.after ||
        old.onLink != widget.onLink) {
      _built.clear();
    }
  }

  @override
  Widget build(BuildContext context) {
    final i = widget.item;
    return i.open ? ListenableBuilder(listenable: i, builder: _blocks) : _blocks(context, null);
  }

  Widget _blocks(BuildContext _, Widget? _) {
    final d = widget.item.doc, from = widget.from;
    final tail = d.tail;
    final all = [for (var k = from; k < d.closed.length; k++) d.closed[k], ...tail];
    _built.removeWhere((k, _) => k >= all.length);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (k, b) in all.indexed)
          // Found by where it stands in its passage, when it was a row of its own before.
          MetaData(
            metaData: (widget.item, from + k),
            child: _block(
              k,
              b,
              goesOn: k + 1 < all.length && all[k + 1].continues,
              last: k + 1 == all.length,
            ),
          ),
      ],
    );
  }

  BlockView _block(int k, Block b, {required bool goesOn, required bool last}) {
    final old = _built[k];
    final i = widget.item, from = widget.from;
    if (old != null && identical(old.block, b) && old.goesOn == goesOn && old.closes == last) {
      return old;
    }
    return _built[k] = BlockView(
      b,
      voice: i.kind,
      by: i.name,
      opens: from + k == 0,
      afterTool: from + k == 0 && widget.after,
      goesOn: goesOn,
      closes: last,
      attached: i.attached,
      wordless: i.wordless,
      whole: () => wholeCode([...i.doc.closed, ...i.doc.tail], from + k),
      onLink: widget.onLink,
    );
  }
}

/// The beginning of something that was said, on its tile: for what is not among the rows. Built whole,
/// so not all of it.
class PromptTile extends StatelessWidget {
  const PromptTile(this.item, {super.key});
  final ItemModel item;
  static const most = 12;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context);
    final all = [...item.doc.closed.take(most + 1), ...item.doc.tail];
    final blocks = all.take(most).toList();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (k, b) in blocks.indexed)
          BlockView(
            b,
            voice: item.kind,
            by: item.name,
            opens: k == 0,
            goesOn: k + 1 < blocks.length && blocks[k + 1].continues,
            closes: k + 1 == blocks.length,
            attached: item.attached,
            wordless: item.wordless,
          ),
        if (all.length > most)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Text(
              'The rest is shown once it is heard',
              textAlign: TextAlign.right,
              style: t.type.label.ink(t.colors.ink3),
            ),
          ),
      ],
    );
  }
}

/// One text with what is in it, as a cell of a table has it: its links are taken as others are.
class InlineText extends StatefulWidget {
  const InlineText(this.source, this.style, this.code, {super.key, this.textAlign});
  final String source;
  final TextStyle style, code;
  final TextAlign? textAlign;
  @override
  State<InlineText> createState() => _InlineTextState();
}

class _InlineTextState extends State<InlineText> {
  final _recognizers = <GestureRecognizer>[];
  void _clear() {
    for (final r in _recognizers) {
      r.dispose();
    }
    _recognizers.clear();
  }

  @override
  void dispose() {
    _clear();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _clear();
    return Text.rich(
      inlineSpan(
        widget.source,
        widget.style,
        widget.code,
        Ax.of(context).colors,
        links: LinkScope.maybeOf(context),
        recognizers: _recognizers,
      ),
      textAlign: widget.textAlign,
    );
  }
}

/// The links of what an item says, each once: for the keyboard, which stops at no words.
List<Link> linksOf(ItemModel i, String? root) {
  if (!i.rich) return const [];
  final out = <String, Link>{};
  for (final b in [...i.doc.closed, ...i.doc.tail]) {
    if (b.kind == BlockKind.code || b.kind == BlockKind.rule) continue;
    for (final (words, url, _) in linkedRuns(inlineRuns(b.text))) {
      if (url == null || out.containsKey(url)) continue;
      if (linkOf(url, words, root: root) case final l?) out[url] = l;
      if (out.length >= 100) return out.values.toList();
    }
  }
  return out.values.toList();
}

/// All of a code block that was cut into parts, from any of them.
String wholeCode(List<Block> blocks, int at) {
  var from = at;
  while (from > 0 && blocks[from].continues) {
    from--;
  }
  var to = at + 1;
  while (to < blocks.length && blocks[to].continues) {
    to++;
  }
  return blocks.sublist(from, to).map((b) => b.text).join('\n');
}

class BlockView extends StatefulWidget {
  const BlockView(
    this.block, {
    required this.voice,
    super.key,
    this.by = '',
    this.opens = false,
    this.afterTool = false,
    this.goesOn = false,
    this.closes = false,
    this.whole,
    this.onLink,
    this.attached = const [],
    this.wordless = false,
  });

  /// What came with it, over its first words; there may be none of them.
  final List<Attached> attached;
  final bool wordless;
  final String Function()? whole;
  final Block block;
  final ItemKind voice;

  /// Of a request: the agent that made it, if it is not a person's.
  final String by;

  /// First of its item; after a run of tools; continued by the next block; last of its item.
  final bool opens, afterTool, goesOn, closes;
  final void Function(String url)? onLink;
  @override
  State<BlockView> createState() => _BlockViewState();
}

class _BlockViewState extends State<BlockView> {
  final _recognizers = <GestureRecognizer>[];
  void _clear() {
    for (final r in _recognizers) {
      r.dispose();
    }
    _recognizers.clear();
  }

  @override
  void dispose() {
    _clear();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _clear();
    final t = Ax.of(context), c = t.colors, b = widget.block;
    final ink = switch (widget.voice) {
      ItemKind.reasoning => c.ink3,
      _ => c.ink1,
    };
    final base = t.type.prose.ink(ink);
    final code = t.type.code.copyWith(height: base.height, color: c.codeInline, fontSize: 13);
    Widget text(TextStyle s, {bool header = false}) {
      final words = inlineSpan(
        b.text,
        s,
        code,
        c,
        onLink: widget.onLink,
        links: LinkScope.maybeOf(context),
        recognizers: _recognizers,
      );
      final w = ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: _measure),
        child: CodeTiles(
          words: words,
          color: c.codeTile,
          child: Text.rich(words, style: s),
        ),
      );
      return header ? Semantics(header: true, child: w) : w;
    }

    final asked = widget.voice == ItemKind.prompt;
    Widget left(Widget w) => Align(
      alignment: Alignment.topLeft,
      heightFactor: 1,
      widthFactor: asked ? 1 : null,
      child: w,
    );
    var child = switch (b.kind) {
      BlockKind.paragraph => left(text(base)),
      BlockKind.heading => left(
        text(
          (b.level == 1
                  ? t.type.heading
                  : b.level == 2
                  ? t.type.title
                  : t.type.uiStrong)
              .ink(ink),
          header: true,
        ),
      ),
      BlockKind.item => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _Marker(b.marker, base),
          Expanded(child: left(text(base))),
        ],
      ),
      BlockKind.quote => left(
        DecoratedBox(
          decoration: BoxDecoration(
            border: Border(left: BorderSide(color: c.ink4, width: 2)),
          ),
          child: Padding(padding: const EdgeInsets.only(left: 14), child: text(base.ink(c.ink3))),
        ),
      ),
      BlockKind.rule => Padding(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: const Hairline(),
      ),
      BlockKind.code => CodeBlock(b, goesOn: widget.goesOn, whole: widget.whole),
      BlockKind.table => Taking(
        text: () => TableBlock.csv(b.text),
        copy: 'Copy as CSV',
        low: true,
        child: TableBlock(b.text),
      ),
    };
    // An item's marker stands in the column of its own depth; what belongs to it stands after.
    final indent = (b.kind == BlockKind.item ? b.depth - 1 : b.depth) * 22.0;
    if (indent > 0) {
      child = Padding(
        padding: EdgeInsets.only(left: indent),
        child: child,
      );
    }
    final top = b.continues
        ? 0.0
        : widget.opens
        ? (widget.afterTool ? 15.0 : 19.0)
        : b.kind == BlockKind.heading
        ? 20.0
        : b.kind == BlockKind.item
        ? 6.0
        : 11.0;
    if (widget.voice == ItemKind.plan && widget.opens) {
      child = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          SelectionContainer.disabled(child: Text('Plan', style: t.type.label.ink(c.ink3))),
          const SizedBox(height: 4),
          child,
        ],
      );
    }
    if (asked && widget.opens && widget.by.isNotEmpty) {
      child = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          SelectionContainer.disabled(
            child: Text('From ${oneLine(literal(widget.by), 60)}', style: t.type.label.ink(c.ink3)),
          ),
          const SizedBox(height: 2),
          child,
        ],
      );
    }
    final gave = asked && widget.opens && widget.attached.isNotEmpty;
    if (gave) {
      child = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          SelectionContainer.disabled(child: AttachedList(widget.attached)),
          if (!widget.wordless) ...[const SizedBox(height: 8), child],
        ],
      );
    }
    if (asked) {
      child = _Voice(
        child,
        opens: widget.opens,
        closes: widget.closes,
        gap: top,
        // Parts of one request are as wide as each other.
        fits:
            widget.opens && widget.closes && b.kind != BlockKind.code && b.kind != BlockKind.table,
      );
    }
    child = Padding(
      // The tile begins above its words, which stay on the line any others would.
      padding: EdgeInsets.only(
        top: !asked
            ? top
            : widget.opens
            ? top - _Voice.pad
            : 0,
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: asked ? _asked : _measure),
        child: child,
      ),
    );
    child = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Align(
          alignment: asked ? Alignment.topRight : Alignment.topLeft,
          heightFactor: 1,
          child: child,
        ),
        // At the right, so that it is read after the words and not among them.
        SizedBox(
          width: double.infinity,
          child: Align(
            alignment: Alignment.topRight,
            heightFactor: 1,
            child: CopyGap(widget.goesOn || b.kind == BlockKind.item ? '\n' : '\n\n'),
          ),
        ),
      ],
    );
    if (!widget.opens) return child;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: switch (widget.voice) {
        ItemKind.prompt => widget.by.isEmpty ? 'Request' : 'Request from ${widget.by}',
        ItemKind.reasoning => 'Reasoning',
        ItemKind.plan => 'Plan',
        _ => 'Answer',
      },
      child: child,
    );
  }
}

/// What was asked stands on a tile of its own, at the right, so it is found when scrolling back. The
/// words themselves are as strong as any others.
class _Voice extends StatelessWidget {
  const _Voice(
    this.child, {
    required this.opens,
    required this.closes,
    required this.gap,
    required this.fits,
  });

  /// As wide as its words.
  final bool fits;
  final Widget child;
  final bool opens, closes;
  final double gap;
  static const pad = 9.0;
  @override
  Widget build(BuildContext context) {
    final c = Ax.of(context).colors;
    final tile = _Marked.of(context) ? c.slab : c.plate;
    final inner = SizedBox(
      width: fits ? null : double.infinity,
      child: Padding(
        padding: EdgeInsets.fromLTRB(14, opens ? pad : gap, 14, closes ? pad : 0),
        child: child,
      ),
    );
    if (opens && closes) return Surface(tile, radius: AxRadius.card, child: inner);
    // Parts of one tile, each a row of its own: they make one shape, without its edges.
    const r = Radius.circular(AxRadius.card);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: tile.fill,
        borderRadius: BorderRadius.vertical(
          top: opens ? r : Radius.zero,
          bottom: closes ? r : Radius.zero,
        ),
      ),
      child: inner,
    );
  }
}

class _Marker extends StatelessWidget {
  const _Marker(this.marker, this.style);
  final String marker;
  final TextStyle style;
  @override
  Widget build(BuildContext context) {
    final c = Ax.of(context).colors;
    if (marker == 'todo' || marker == 'done') {
      return Semantics(
        label: marker == 'done' ? 'done' : 'to do',
        child: SizedBox(
          width: 22,
          height: MediaQuery.textScalerOf(context).scale(style.fontSize!) * style.height!,
          child: Align(
            alignment: Alignment.centerLeft,
            child: marker == 'done'
                ? AxGlyph(AxIcon.check, color: c.doneText)
                : DecoratedBox(
                    decoration: BoxDecoration(
                      border: Border.all(color: c.idle, width: 1.3),
                      borderRadius: BorderRadius.circular(2.5),
                    ),
                    child: const SizedBox.square(dimension: 11),
                  ),
          ),
        ),
      );
    }
    final bullet = marker == '•';
    // Wide enough for any number, with the same gap before the words.
    final mark = style.copyWith(color: c.ink4);
    if (bullet) {
      return ConstrainedBox(
        constraints: const BoxConstraints(minWidth: 22),
        child: Text('$marker ', softWrap: false, style: mark),
      );
    }
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        ConstrainedBox(
          constraints: const BoxConstraints(minWidth: 22),
          child: Text(marker, softWrap: false, textAlign: TextAlign.right, style: mark),
        ),
        // A space that counts when it is copied, and that right alignment cannot drop.
        const SizedBox(width: 8, child: CopyGap(' ')),
      ],
    );
  }
}

class CodeBlock extends StatefulWidget {
  const CodeBlock(this.block, {super.key, this.goesOn = false, this.whole});
  final Block block;
  final bool goesOn;

  /// What Copy copies, if it is more than is shown here.
  final String Function()? whole;
  static const maxColumns = 2000;
  @override
  State<CodeBlock> createState() => _CodeBlockState();
}

class _CodeBlockState extends State<CodeBlock> {
  bool _over = false, _within = false, _copied = false;

  Future<void> _copy() async {
    // What was written, all of it, not what is shown.
    await Clipboard.setData(ClipboardData(text: widget.whole?.call() ?? widget.block.text));
    if (mounted) setState(() => _copied = true);
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, b = widget.block;
    final style = t.type.code;
    final said = b.text.split('\n');
    final language = languageOf(b.language), plain = isPlain(b.language);
    final open = language == null ? null : opens(language, said);
    final lines = [
      for (final l in said)
        l.length > CodeBlock.maxColumns
            ? '${literal(cutTo(l, CodeBlock.maxColumns))} … ${l.length - CodeBlock.maxColumns} more'
            : literal(l),
    ];
    const r = Radius.circular(AxRadius.block);
    return MouseRegion(
      onEnter: (_) => setState(() => _over = true),
      onExit: (_) => setState(() => _over = _copied = false),
      child: Stack(
        children: [
          ClipRRect(
            borderRadius: BorderRadius.vertical(
              top: b.continues ? Radius.zero : r,
              bottom: widget.goesOn ? Radius.zero : r,
            ),
            child: ColoredBox(
              color: c.block.fill,
              child: SizedBox(
                width: double.infinity,
                child: SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  padding: EdgeInsets.fromLTRB(
                    14,
                    b.continues ? 0 : 11,
                    14,
                    widget.goesOn ? 0 : 11,
                  ),
                  child: Text.rich(
                    TextSpan(
                      children: [
                        for (final (i, l) in lines.indexed) ...[
                          if (i > 0) const TextSpan(text: '\n'),
                          plain
                              ? TextSpan(text: l, style: style.ink(c.codePlain))
                              : highlight(
                                  l,
                                  style,
                                  c,
                                  language: language,
                                  open: open?[i] ?? nothingOpen,
                                ),
                        ],
                      ],
                    ),
                    style: style,
                    softWrap: false,
                  ),
                ),
              ),
            ),
          ),
          if (!b.continues)
            Positioned(
              right: 5,
              top: 5,
              child: SelectionContainer.disabled(
                child: Focus(
                  canRequestFocus: false,
                  skipTraversal: true,
                  onFocusChange: (v) => setState(() => _within = v),
                  child: Opacity(
                    opacity: _over || _within ? 1 : 0,
                    // Hidden from the eye until wanted, never from a screen reader.
                    alwaysIncludeSemantics: true,
                    child: AxButton(label: _copied ? 'Copied' : 'Copy', size: 28, onPressed: _copy),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class TableBlock extends StatelessWidget {
  const TableBlock(this.source, {super.key});
  final String source;
  static const maxColumns = 12, maxCell = 1000;

  /// Whole, for where it goes on.
  static String csv(String source) {
    final raw = [for (final l in source.split('\n')) cells(l, whole: true)];
    return csvOf([
      for (final (i, r) in raw.indexed)
        if (!(i == 1 && raw.length > 1 && _rules(r))) r,
    ]);
  }

  static bool _rules(List<String> r) => r.every((x) => x.replaceAll(RegExp('[:-]'), '').isEmpty);

  static List<String> cells(String l, {bool whole = false}) {
    var x = l.trim();
    if (x.startsWith('|')) x = x.substring(1);
    final out = <String>[];
    final b = StringBuffer();
    for (var i = 0; i < x.length; i++) {
      if (x[i] == r'\' && i + 1 < x.length && x[i + 1] == '|') {
        b.write('|');
        i++;
      } else if (x[i] == '|') {
        out.add(b.toString().trim());
        b.clear();
      } else {
        b.write(x[i]);
      }
    }
    if (b.toString().trim().isNotEmpty || !x.endsWith('|')) out.add(b.toString().trim());
    if (whole) return out;
    return [for (final e in out.take(maxColumns)) e.length > maxCell ? '${cutTo(e, maxCell)}…' : e];
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final raw = source.split('\n').map(cells).toList();
    final head = raw.length > 1 && _rules(raw[1]);
    final align = [
      if (head)
        for (final x in raw[1])
          x.endsWith(':')
              ? (x.startsWith(':') ? TextAlign.center : TextAlign.right)
              : TextAlign.left,
    ];
    final rows = [
      for (final (i, r) in raw.indexed)
        if (!(head && i == 1)) r,
    ];
    final n = rows.fold(0, (m, r) => r.length > m ? r.length : m);
    if (n == 0) return const SizedBox.shrink();
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: Table(
        defaultColumnWidth: const IntrinsicColumnWidth(),
        children: [
          for (final (i, r) in rows.indexed)
            TableRow(
              decoration: BoxDecoration(
                border: Border(bottom: BorderSide(color: c.hairline)),
              ),
              children: [
                for (var k = 0; k < n; k++)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(0, 5, 22, 5),
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 340),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Flexible(
                            child: InlineText(
                              k < r.length ? r[k] : '',
                              head && i == 0 ? t.type.labelStrong : t.type.ui.ink(c.ink2),
                              t.type.codeSmall,
                              textAlign: k < align.length ? align[k] : TextAlign.left,
                            ),
                          ),
                          CopyGap(k + 1 < n ? '\t' : '\n'),
                        ],
                      ),
                    ),
                  ),
              ],
            ),
        ],
      ),
    );
  }
}

/// What a call changed, file by file.
class _Changes extends StatelessWidget {
  const _Changes(this.diff);
  final String diff;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final files = readDiffs(diff, atAll: 400);
    final left = files.fold(0, (n, f) => n + f.left);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final f in files) ...[
          if (files.length > 1)
            Padding(
              padding: const EdgeInsets.only(top: 4, bottom: 4),
              child: Text(oneLine(literal(f.path), 200), style: t.type.codeSmall.ink(c.ink3)),
            ),
          DiffLines(f.lines, path: f.path),
        ],
        if (left > 0)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Text('$left more lines', style: t.type.small.ink(c.ink3)),
          ),
      ],
    );
  }
}

/// A tool call, as one line; its output opens under it.
class ToolRow extends StatelessWidget {
  const ToolRow(this.item, {super.key, this.opened = false, this.onToggle});
  final ItemModel item;
  final bool opened;
  final VoidCallback? onToggle;
  static const maxOutput = 20000;

  /// Also by the names that other harnesses have for the same.
  static AxIcon iconOf(String name) => switch (name.toLowerCase()) {
    'read' || 'notebookread' => AxIcon.file,
    'edit' || 'write' || 'patch' || 'multiedit' || 'notebookedit' || 'apply_patch' => AxIcon.edit,
    'search' || 'glob' || 'list' || 'grep' || 'ls' || 'find' => AxIcon.search,
    'shell' || 'test' || 'job' || 'bash' || 'execute' || 'exec_command' => AxIcon.terminal,
    'fetch' || 'webfetch' || 'websearch' => AxIcon.web,
    'delegate' || 'agent' || 'task' => AxIcon.delegate,
    'plan' || 'todo' || 'todowrite' || 'taskcreate' || 'taskupdate' || 'tasklist' => AxIcon.list,
    _ => AxIcon.more,
  };

  /// What is being done, and what was done, as a person would say it.
  static (String, String)? verbs(String tool) => switch (tool.toLowerCase()) {
    'read' || 'notebookread' => ('Reading', 'Read'),
    'edit' ||
    'write' ||
    'multiedit' ||
    'notebookedit' ||
    'patch' ||
    'apply_patch' => ('Editing', 'Edited'),
    'search' || 'glob' || 'list' || 'grep' || 'ls' || 'find' => ('Searching', 'Searched'),
    'shell' || 'test' || 'job' || 'bash' || 'execute' || 'exec_command' => ('Running', 'Ran'),
    'fetch' || 'webfetch' || 'websearch' => ('Fetching', 'Fetched'),
    'delegate' || 'agent' || 'task' => ('Working with another agent', 'Worked with another agent'),
    'plan' => ('Writing a plan', 'Wrote a plan'),
    'todo' ||
    'todowrite' ||
    'taskcreate' ||
    'taskupdate' => ('Updating its plan', 'Updated its plan'),
    _ => null,
  };

  static bool isPatch(String name) => const {'patch', 'apply_patch'}.contains(name.toLowerCase());

  /// The files a call has changed, as its result says.
  static List<String> patched(ItemModel i) {
    final r = i.result;
    final diff = r is Map ? r['diff'] : null;
    if (diff is! String) return const [];
    // A diff may be long, and what it is asked for is drawn often.
    return _patched[r as Object] ??= [for (final f in readDiffs(diff, atAll: 0)) f.path];
  }

  static final _patched = Expando<List<String>>();

  /// What a call is about, in a word or a line.
  static String detailOf(Object? args) {
    if (args is! Map) return '${args ?? ''}';
    if (args['do'] case final String todo) {
      final rest = [args['name'], args['text'] ?? args['command']].nonNulls.join(': ');
      return rest.isEmpty ? todo : '$todo $rest';
    }
    for (final k in const ['path', 'file_path', 'command', 'pattern', 'url', 'query', 'title']) {
      if (args[k] case final v?) return '$v';
    }
    // A list is not a line, and is shown where it belongs.
    final first = args.values.firstOrNull;
    return first is List || first is Map ? '' : '${first ?? ''}';
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final args = item.args;
    final notice = item.kind == ItemKind.notice;
    if (notice) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 3),
        child: Text(visible(item.plain), style: t.type.ui.ink(c.ink3)),
      );
    }
    // A patch is named by what it changed, and never by its own text.
    final patch = isPatch(item.name);
    final detail = patch
        ? patched(item).join(', ')
        // It stands under it, whole.
        : item.name == 'plan'
        ? ''
        : detailOf(args);
    final shown = item.argsCut > 0 && !patch
        ? '${bytesOf(item.argsCut)} of arguments, not kept'
        : oneLine(literal(cutTo(detail, 800)), 400);
    final result = item.result;
    final summary = item.resultCut > 0
        ? '${bytesOf(item.resultCut)}, not kept'
        : result is Map
        ? oneLine('${result['summary'] ?? ''}', 160)
        : '';
    final name = item.name.isEmpty ? 'tool' : item.name;
    final output = item.plain;
    final diff = result is Map && result['diff'] is String && (result['diff'] as String).isNotEmpty
        ? result['diff'] as String
        : null;
    final line = WorkLine(
      icon: ToolRow.iconOf(item.name),
      name: switch (verbs(name)) {
        (final now, final then) => item.open ? now : then,
        null => name[0].toUpperCase() + name.substring(1),
      },
      detail: shown,
      result: item.open
          ? ''
          : switch (item.outcome!) {
              Outcome.cancelled => 'cancelled',
              Outcome.interrupted => 'interrupted',
              Outcome.failed => summary.isEmpty ? 'failed' : summary,
              _ => summary,
            },
      failed: item.outcome == Outcome.failed,
      more: output.isEmpty ? null : opened,
    );
    return Align(
      alignment: Alignment.topLeft,
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: _measure),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (output.isEmpty)
              line
            else
              Pressable(
                label: shown.isEmpty ? name : '$name $shown',
                hint: opened ? 'Hide output' : 'Show output',
                expanded: opened,
                radius: 0,
                onPressed: onToggle ?? () {},
                builder: (_, s) => DecoratedBox(
                  decoration: BoxDecoration(
                    color: s.hovered ? c.hover : null,
                    borderRadius: BorderRadius.circular(AxRadius.key),
                  ),
                  child: line,
                ),
              ),
            if (opened && diff != null)
              Padding(padding: const EdgeInsets.fromLTRB(26, 4, 0, 6), child: _Changes(diff))
            else if (opened && output.isNotEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(26, 4, 0, 6),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (output.length > maxOutput)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 4),
                        child: Text(
                          'The last part of ${output.length} characters. Copy takes all of them.',
                          style: t.type.small.ink(c.ink3),
                        ),
                      ),
                    CodeBlock(
                      // The line ends of another system are line ends.
                      Block(BlockKind.code, cutFrom(output, maxOutput).replaceAll('\r\n', '\n')),
                      whole: () => output,
                    ),
                  ],
                ),
              ),
            const CopyGap('\n'),
          ],
        ),
      ),
    );
  }
}
