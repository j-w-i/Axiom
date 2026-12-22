import 'dart:async';
import 'dart:isolate';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../patterns/models.dart';
import '../patterns/transcript_parts.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/tokens.dart';
import 'remarks.dart';

/// Where [words] stand in what has changed: which file, which of its lines. Large and small letters
/// are the same; no more than [mostInDiff].
List<(int, int)> placesInDiff(List<List<DiffLine>> files, String words) {
  final w = words.toLowerCase();
  final out = <(int, int)>[];
  if (w.trim().isEmpty) return out;
  for (final (i, lines) in files.indexed) {
    for (final (k, l) in lines.indexed) {
      if (!l.text.toLowerCase().contains(w)) continue;
      out.add((i, k));
      if (out.length == mostInDiff) return out;
    }
  }
  return out;
}

const mostInDiff = 1000;

/// By itself: what is made within a method takes all with it that the method holds, which cannot go.
Future<List<(int, int)>> _elsewhere(List<List<DiffLine>> files, String words) =>
    Isolate.run(() => placesInDiff(files, words));

/// Up to this many lines are gone through where the screen is drawn; more, elsewhere.
const _fewLines = 2000;

/// Finding in what has changed: what is looked for, where it was found, and which of that is shown.
class FindInDiff extends ChangeNotifier {
  FindInDiff({required this.isOpen, required this.setOpen, required this.at}) {
    words.addListener(_typed);
  }

  /// Whether a file's change is read, and that it is to be or not.
  final bool Function(String path) isOpen;
  final void Function(String path, {required bool open}) setOpen;

  /// How far down the file is, at least, for [reach]; and what is scrolled.
  final (ScrollController, double) Function(String path) at;

  final words = TextEditingController();
  final focus = FocusNode(debugLabel: 'find in the changes');
  final place = GlobalKey();

  /// All that is searched: it has the keyboard where what had it before is gone out of sight.
  final home = FocusNode(debugLabel: 'the changes', skipTraversal: true);

  bool open = false;
  List<FileDiff> _files = const [];
  List<List<DiffLine>> _lines = const [];
  bool _whole = true, _gone = false;
  List<(int, int)> _hits = const [];
  int _now = -1, _asked = 0;
  String _was = '';
  Timer? _soon;
  FocusNode? _back;

  /// What only this has opened: it is closed again.
  final _opened = <String>{};

  /// Where the found line that is shown is.
  (String, DiffLine)? get lit {
    if (!open || _now < 0 || _now >= _hits.length) return null;
    final (f, l) = _hits[_now];
    return (_files[f].path, _lines[f][l]);
  }

  /// What is searched: what was sent, as it is shown. [whole]: that is all there is.
  void take(List<FileDiff> files, {required bool whole, required bool space}) {
    final was = lit;
    // What was found is of the files as they were.
    _hits = const [];
    _now = -1;
    _files = files;
    _whole = whole;
    _lines = [for (final f in files) space ? f.lines : withoutSpace(f.lines)];
    if (open) unawaited(_look(go: false, was: was));
  }

  void begin() {
    if (!open) _back = FocusManager.instance.primaryFocus;
    open = true;
    words.selection = TextSelection(baseOffset: 0, extentOffset: words.text.length);
    notifyListeners();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_gone && open) focus.requestFocus();
    });
    if (_was.trim().isNotEmpty) unawaited(_look(go: false, was: lit));
  }

  void close() {
    if (!open) return;
    _soon?.cancel();
    _asked++;
    open = false;
    for (final p in _opened) {
      setOpen(p, open: false);
    }
    _opened.clear();
    notifyListeners();
    (_back?.context?.mounted ?? false) ? _back!.requestFocus() : home.requestFocus();
    _back = null;
  }

  void _typed() {
    if (words.text == _was) return;
    _was = words.text;
    _soon?.cancel();
    _soon = Timer(const Duration(milliseconds: 120), () => unawaited(_look(go: true)));
  }

  Future<void> _look({required bool go, (String, DiffLine)? was}) async {
    final asked = ++_asked, lines = _lines, w = _was;
    final n = lines.fold(0, (n, l) => n + l.length);
    final found = n <= _fewLines ? placesInDiff(lines, w) : await _elsewhere(lines, w);
    if (_gone || asked != _asked || !open) return;
    _hits = found;
    // What was shown is shown still, if it is there still.
    _now = go
        ? (found.isEmpty ? -1 : 0)
        : found.indexWhere((h) => (_files[h.$1].path, lines[h.$1][h.$2]) == was);
    notifyListeners();
    if (go) unawaited(_show());
  }

  void by(int d) {
    if (_hits.isEmpty) return;
    _now = _now < 0 ? (d > 0 ? 0 : _hits.length - 1) : (_now + d) % _hits.length;
    notifyListeners();
    unawaited(_show());
  }

  Future<void> _show() async {
    final to = lit;
    if (to == null) return;
    if (!isOpen(to.$1)) {
      _opened.add(to.$1);
      setOpen(to.$1, open: true);
    }
    await WidgetsBinding.instance.endOfFrame;
    if (_gone || lit != to) return;
    final (scroll, from) = at(to.$1);
    await reach(scroll, from, () => lit == to ? place.currentContext : null);
  }

  /// How many there are, and in how many files.
  String get count {
    if (_was.trim().isEmpty) return '';
    if (_hits.isEmpty) return 'No results';
    final files = {for (final h in _hits) h.$1}.length;
    final n = _hits.length == mostInDiff ? '$mostInDiff or more' : '${_hits.length}';
    final of = files == 1 ? '1 file' : '$files files';
    return _now < 0 ? '$n in $of' : '${_now + 1} of $n in $of';
  }

  bool get any => _hits.isNotEmpty;

  /// What there is and was not searched, in words.
  String? get rest {
    final left = _files.fold(0, (n, f) => n + f.left);
    if (left == 0 && _whole) return null;
    return left > 0
        ? 'Not all was searched: $left more ${left == 1 ? 'line is' : 'lines are'} not shown here.'
        : 'Not all was searched: there is more than was sent here.';
  }

  @override
  void dispose() {
    _gone = true;
    _soon?.cancel();
    words.dispose();
    focus.dispose();
    home.dispose();
    super.dispose();
  }
}

/// The field, over what has changed.
class FindInDiffBar extends StatelessWidget {
  const FindInDiffBar(this.find, {super.key});
  final FindInDiff find;

  void _enter(int d) {
    final composing = find.words.value.composing;
    if (!composing.isValid || composing.isCollapsed) find.by(d);
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 0, AxSpace.edge, 8),
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): find.close,
          const SingleActivator(LogicalKeyboardKey.enter): () => _enter(1),
          const SingleActivator(LogicalKeyboardKey.enter, shift: true): () => _enter(-1),
        },
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          label: 'Find in the changes',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Row(
                children: [
                  Expanded(
                    child: AxField(
                      label: 'Find in the changes',
                      placeholder: 'Find in the changes',
                      controller: find.words,
                      focusNode: find.focus,
                      leading: AxGlyph(AxIcon.search, color: c.ink3),
                    ),
                  ),
                  const SizedBox(width: 4),
                  AxButton.icon(
                    AxIcon.up,
                    label: 'Previous match',
                    tone: AxTone.quiet,
                    size: 28,
                    onPressed: find.any ? () => find.by(-1) : null,
                  ),
                  AxButton.icon(
                    AxIcon.down,
                    label: 'Next match',
                    tone: AxTone.quiet,
                    size: 28,
                    onPressed: find.any ? () => find.by(1) : null,
                  ),
                  AxButton.icon(
                    AxIcon.close,
                    label: 'Close the search',
                    tone: AxTone.quiet,
                    size: 28,
                    onPressed: find.close,
                  ),
                ],
              ),
              if (find.count.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.fromLTRB(6, 5, 6, 0),
                  child: Wrap(
                    spacing: 10,
                    runSpacing: 2,
                    children: [
                      Semantics(
                        liveRegion: true,
                        child: Text(find.count, style: t.type.small.ink(c.ink2)),
                      ),
                      if (find.rest case final r?)
                        Text(r, style: t.type.small.ink(c.attentionText)),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
