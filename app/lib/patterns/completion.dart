import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../transcript/safe_text.dart';
import '../ui/icons.dart';
import '../ui/press.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';

/// A word that is being written after an @: where it stands with its @, and what has been written of
/// it up to the caret.
typedef Trigger = ({int start, int end, String words});

/// Longer is no name of a file.
const _longest = 300;

/// The @ somebody is writing at, if they are: at the beginning of a word, in the box itself, and not
/// in an address, in code or in what an input method has not finished.
Trigger? triggerAt(TextEditingValue v) {
  final s = v.text, sel = v.selection;
  if (!sel.isValid || !sel.isCollapsed) return null;
  if (v.composing.isValid && !v.composing.isCollapsed) return null;
  final caret = sel.baseOffset;
  final line = caret == 0 ? 0 : s.lastIndexOf('\n', caret - 1) + 1;
  bool white(int i) => i < 0 || i >= s.length || s[i].trim().isEmpty;
  bool begins(int at) => white(at - 1) || '([{'.contains(s[at - 1]);
  Trigger? found;
  // With a quote the name goes on over spaces, until the next one.
  final quote = caret < 2 ? -1 : s.lastIndexOf('@"', caret - 2);
  if (quote >= line && begins(quote) && !s.substring(quote + 2, caret).contains('"')) {
    // What closes it belongs to it, if it is on this line.
    var end = caret;
    while (end < s.length && s[end] != '"' && s[end] != '\n') {
      end++;
    }
    found = (
      start: quote,
      end: end < s.length && s[end] == '"' ? end + 1 : caret,
      words: s.substring(quote + 2, caret),
    );
  } else {
    var at = caret;
    while (at > line && !white(at - 1)) {
      at--;
    }
    while (at < caret && '([{'.contains(s[at])) {
      at++;
    }
    if (at >= caret || s[at] != '@') return null;
    final words = s.substring(at + 1, caret);
    if (words.contains(RegExp('[@"]'))) return null;
    var end = caret;
    while (!white(end)) {
      end++;
    }
    // What ends a sentence or a bracket behind the caret was not written as a part of it.
    while (end > caret && '.,;:!?)]}'.contains(s[end - 1])) {
      end--;
    }
    found = (start: at, end: end, words: words);
  }
  if (found.words.length > _longest || _inCode(s, line, found.start)) return null;
  return found;
}

/// Whether [at], on the line that begins at [line], is in a block of code or in code within a line.
bool _inCode(String s, int line, int at) {
  if ('`'.allMatches(s.substring(line, at)).length.isOdd) return true;
  String? fence;
  for (final l in s.substring(0, line).split('\n')) {
    final m = RegExp(r'^ {0,3}(`{3,}|~{3,})').firstMatch(l)?[1];
    if (m == null) continue;
    if (fence == null) {
      fence = m;
    } else if (m[0] == fence[0] && m.length >= fence.length) {
      fence = null;
    }
  }
  return fence != null;
}

/// How a file is named to an agent: with quotes if it could not be told from the words after it. Null
/// if that is not possible, or if it is not what it looks like (T11).
String? mentionOf(String path) {
  if (path.isEmpty || literal(path) != path || path.contains('\n')) return null;
  if (!path.contains(RegExp(r'[\s"]'))) return '@$path';
  return path.contains('"') ? null : '@"$path"';
}

/// Puts [words] in the place of [from] to [to], as a word of its own.
TextEditingValue putWord(TextEditingValue v, String words, int from, int to) {
  final before = v.text.substring(0, from), after = v.text.substring(to);
  final lead = before.isEmpty || before.endsWith('(') || before[before.length - 1].trim().isEmpty
      ? ''
      : ' ';
  final trail = after.isEmpty || !RegExp(r'^[\s.,;:!?)]').hasMatch(after) ? ' ' : '';
  final all = '$before$lead$words$trail$after';
  // After the space that follows it, whoever put it there.
  final put = from + lead.length + words.length;
  final caret = put < all.length && all[put] == ' ' ? put + 1 : put;
  return TextEditingValue(
    text: all,
    selection: TextSelection.collapsed(offset: caret),
  );
}

/// Something that can be put where the @ is.
class Choice {
  const Choice(this.label, this.insert, {this.icon, this.detail = '', this.whole, this.words = ''});

  /// A file by its name, with its folder and [more] beside it: where the path is longer than its row,
  /// the name is not what is lost. Null if it cannot be named.
  static Choice? file(String path, String words, {String more = ''}) {
    final insert = mentionOf(path);
    if (insert == null) return null;
    final at = path.lastIndexOf('/') + 1;
    return Choice(
      path.substring(at),
      insert,
      icon: AxIcon.file,
      detail: [if (at > 1) path.substring(0, at - 1), if (more.isNotEmpty) more].join(', '),
      whole: path,
      words: words,
    );
  }

  final String label, insert, detail;
  final AxIcon? icon;

  /// What was looked for, and what it is looked for in: something [label] is the end of, or that.
  final String words;
  final String? whole;

  /// The same for other words; null if it does not fit them.
  Choice? fit(String words) => hitsIn(whole ?? label, words) == null
      ? null
      : Choice(label, insert, icon: icon, detail: detail, whole: whole, words: words);

  /// Which letters of [label] are those that were looked for.
  Set<int> get hits {
    final before = (whole ?? label).length - label.length;
    return {
      for (final i in hitsIn(whole ?? label, words) ?? const <int>{})
        if (i >= before) i - before,
    };
  }
}

/// Where what an @ is completed to comes from.
abstract class Completing {
  const Completing();

  /// What is known here.
  List<Choice> now(String words);

  /// What has to be asked for.
  Future<List<Choice>> later(String words);
}

/// What is offered while an @ is written: follows [text] and says what to show.
class Completion extends ChangeNotifier {
  Completion(this.text, this.focus) {
    text.addListener(_moved);
    focus.addListener(_moved);
  }
  final TextEditingController text;
  final FocusNode focus;

  /// Null: nothing is completed.
  Completing? from;

  static const most = 12, soon = Duration(milliseconds: 60);

  Trigger? _at;

  /// Closed by hand for the word that begins here.
  int? _closed;
  List<Choice> _now = const [], _later = const [];
  int _active = 0, _asked = 0;
  Timer? _soon;
  bool _gone = false;

  List<Choice> get choices {
    final here = {for (final c in _now) c.insert};
    return [..._now, ..._later.where((c) => !here.contains(c.insert))].take(most).toList();
  }

  bool get open => _at != null && (_now.isNotEmpty || _later.isNotEmpty);
  int get active => _active;
  set active(int i) {
    if (i == _active || i < 0 || i >= choices.length) return;
    _active = i;
    notifyListeners();
  }

  void _moved() {
    final from = this.from;
    var at = from == null || !focus.hasFocus ? null : triggerAt(text.value);
    if (at?.start != _closed) _closed = null;
    if (_closed != null) at = null;
    if (at == _at) return;
    final was = open, same = at?.words == _at?.words && _at != null;
    _at = at;
    if (at == null) {
      _soon?.cancel();
      _asked++;
      _now = _later = const [];
      if (was) notifyListeners();
      return;
    }
    if (same) return;
    _active = 0;
    _now = from!.now(at.words);
    // Those of before that still fit stay until there are others: nothing is offered that does not
    // fit what is written.
    _later = [for (final c in _later) ?c.fit(at.words)];
    final n = ++_asked, words = at.words;
    _soon?.cancel();
    _soon = Timer(soon, () async {
      List<Choice> all;
      try {
        all = await from.later(words);
      } on Object {
        // It is a help and not an answer: without one there is nothing to help with.
        all = const [];
      }
      if (_gone || n != _asked) return;
      final chosen = _active < choices.length ? choices[_active].insert : null;
      _later = all;
      // What was chosen meanwhile stays chosen, wherever it stands now.
      final again = choices.indexWhere((c) => c.insert == chosen);
      _active = _active == 0 || again < 0 ? 0 : again;
      notifyListeners();
    });
    notifyListeners();
  }

  void close() {
    _closed = _at?.start;
    _moved();
  }

  void take([int? i]) {
    final at = _at, all = choices;
    if (at == null || all.isEmpty) return;
    final c = all[i ?? _active];
    _at = null;
    _asked++;
    _soon?.cancel();
    _now = _later = const [];
    final put = putWord(text.value, c.insert, at.start, at.end);
    // If it still looks like one, it is done with.
    _closed = triggerAt(put)?.start;
    text.value = put;
    notifyListeners();
  }

  /// Its keys, while it is open; before anything else the box does with them.
  KeyEventResult key(KeyEvent e) {
    if (!open || e is KeyUpEvent) return KeyEventResult.ignored;
    final k = HardwareKeyboard.instance;
    if (k.isShiftPressed || k.isAltPressed || k.isControlPressed || k.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final n = choices.length;
    switch (e.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        active = (_active + 1) % n;
      case LogicalKeyboardKey.arrowUp:
        active = (_active - 1 + n) % n;
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter || LogicalKeyboardKey.tab:
        if (e is KeyDownEvent) take();
      case LogicalKeyboardKey.escape:
        close();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  void dispose() {
    _gone = true;
    _soon?.cancel();
    text.removeListener(_moved);
    focus.removeListener(_moved);
    super.dispose();
  }
}

/// Which letters of [label] are those of [words]: together if they are there together, the last such
/// place counting, or else one after another. Null if it does not have them.
Set<int>? hitsIn(String label, String words) {
  final l = label.toLowerCase(), w = words.toLowerCase().replaceAll(RegExp(r'\s+'), '');
  if (w.isEmpty) return const {};
  // A letter may be another length in small.
  if (l.length != label.length) return l.contains(w) ? const {} : null;
  final at = l.lastIndexOf(w);
  if (at >= 0) return {for (var i = 0; i < w.length; i++) at + i};
  final out = <int>{};
  var from = 0;
  for (var i = 0; i < w.length; i++) {
    final k = l.indexOf(w[i], from);
    if (k < 0) return null;
    out.add(k);
    from = k + 1;
  }
  return out;
}

/// Holds the box, and shows over it what can be put there.
class Completes extends StatefulWidget {
  const Completes(this.of, {required this.child, super.key});
  final Completion of;
  final Widget child;
  @override
  State<Completes> createState() => _CompletesState();
}

class _CompletesState extends State<Completes> {
  final _ctl = OverlayPortalController();
  final _link = LayerLink();
  final _scroll = ScrollController();
  double _above = 0, _wide = 0;

  @override
  void initState() {
    super.initState();
    widget.of.addListener(_changed);
  }

  @override
  void didUpdateWidget(Completes old) {
    super.didUpdateWidget(old);
    if (identical(old.of, widget.of)) return;
    old.of.removeListener(_changed);
    widget.of.addListener(_changed);
  }

  @override
  void dispose() {
    widget.of.removeListener(_changed);
    _scroll.dispose();
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    if (widget.of.open && !_ctl.isShowing) {
      final box = context.findRenderObject()! as RenderBox;
      final over = Overlay.of(context).context.findRenderObject()! as RenderBox;
      _above = box.localToGlobal(Offset.zero, ancestor: over).dy - 14;
      _wide = box.size.width;
    }
    setState(() => widget.of.open ? _ctl.show() : _ctl.hide());
    if (widget.of.open) WidgetsBinding.instance.addPostFrameCallback((_) => _bring());
  }

  /// The one that is chosen is in sight.
  void _bring() {
    if (!mounted || !_scroll.hasClients || !widget.of.open) return;
    final p = _scroll.position, n = widget.of.choices.length;
    final one = (p.maxScrollExtent + p.viewportDimension) / n;
    final top = one * widget.of.active, low = top + one - p.viewportDimension;
    if (p.pixels > top) p.jumpTo(top);
    if (p.pixels < low) p.jumpTo(low);
  }

  Widget _row(BuildContext context, int i, Choice c, {required int of}) {
    final t = Ax.of(context), k = t.colors, active = i == widget.of.active;
    final base = t.type.ui.ink(k.ink1);
    final hits = c.hits;
    // Where two pieces of the same kind meet they are one.
    final spans = <TextSpan>[];
    var from = 0;
    for (var j = 1; j <= c.label.length; j++) {
      final hit = hits.contains(from);
      if (j < c.label.length && hits.contains(j) == hit) continue;
      spans.add(
        TextSpan(text: c.label.substring(from, j), style: hit ? t.type.uiStrong.ink(k.ink1) : null),
      );
      from = j;
    }
    return Semantics(
      button: true,
      selected: active,
      label: [c.label, if (c.detail.isNotEmpty) c.detail, '${i + 1} of $of'].join(', '),
      onTap: () => widget.of.take(i),
      child: ExcludeSemantics(
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          // The pointer that is there already chooses nothing: only one that moves does.
          onHover: (_) => widget.of.active = i,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => widget.of.take(i),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: active ? k.hover : null,
                borderRadius: BorderRadius.circular(AxRadius.key),
              ),
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: AxSpace.row,
                  vertical: t.density.pad / 2 + 1,
                ),
                child: Row(
                  children: [
                    if (c.icon case final icon?) ...[
                      AxGlyph(icon, color: k.ink3),
                      const SizedBox(width: 8),
                    ],
                    Flexible(
                      child: Text.rich(
                        TextSpan(children: spans),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: base,
                      ),
                    ),
                    if (c.detail.isNotEmpty) ...[
                      const SizedBox(width: 10),
                      Flexible(
                        child: Text(
                          c.detail,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: t.type.small.ink(k.ink3),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _menu(BuildContext context) {
    final c = widget.of, all = c.choices;
    if (all.isEmpty) return const SizedBox.shrink();
    final now = all[c.active.clamp(0, all.length - 1)];
    return Align(
      alignment: Alignment.topLeft,
      child: CompositedTransformFollower(
        link: _link,
        showWhenUnlinked: false,
        targetAnchor: Alignment.topLeft,
        followerAnchor: Alignment.bottomLeft,
        offset: const Offset(0, -6),
        // The keyboard stays in the box while something here is pressed.
        child: TextFieldTapRegion(
          child: Settle(
            stamp: null,
            fresh: true,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                minWidth: _wide,
                maxWidth: _wide,
                maxHeight: _above < 80 ? 80 : _above,
              ),
              child: Surface(
                Ax.of(context).colors.overlay,
                radius: AxRadius.card,
                child: Semantics(
                  container: true,
                  explicitChildNodes: true,
                  label: 'Files and agents',
                  child: Stack(
                    children: [
                      // The keyboard is in the box: what is chosen here is said.
                      Semantics(
                        liveRegion: true,
                        label: '${now.label}, ${c.active + 1} of ${all.length}',
                        child: const SizedBox(width: 1, height: 1),
                      ),
                      SingleChildScrollView(
                        controller: _scroll,
                        padding: const EdgeInsets.all(AxSpace.menu),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            for (final (i, x) in all.indexed) _row(context, i, x, of: all.length),
                          ],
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
    );
  }

  @override
  Widget build(BuildContext context) => OverlayPortal(
    controller: _ctl,
    overlayChildBuilder: _menu,
    child: CompositedTransformTarget(link: _link, child: widget.child),
  );
}
