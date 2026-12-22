import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/filled.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'sessions.dart' show folderName;

/// What was handed in for a box from outside (`axiom open --prompt`). A program could have done
/// that: it is said for as long as the words stand there, nothing of its person's is replaced, and
/// nothing is sent before they could be seen.
class Handed extends ChangeNotifier {
  Handed(this.say, this.folder, {this.asItWas}) {
    say.addListener(_written);
  }

  /// What was set beside the box when it was asked, to be had again.
  final VoidCallback Function()? asItWas;

  /// The box, and where the session is to work.
  final TextEditingController say, folder;

  /// Words of outside are in the box, and how many characters were taken out of them.
  bool inside = false;
  int hidden = 0;

  /// What came while something else stood there, and for which folder. The last one.
  (String, Filled)? offered;

  /// What was put aside for it.
  String? aside;

  /// What stood in the box before words of outside were added to it.
  String? _under;

  /// Whether its person can have their own words again.
  bool get hasMine => inside && _under != null || aside != null;

  /// Where those were to work, and where what came for them works.
  (String, VoidCallback)? _before;

  /// What stood in the box while words of outside were in it: undone, it stands there again.
  final _stood = <int>{};
  static const _most = 4096;

  /// It cannot be sent yet.
  bool get held => _held;
  bool _held = false;
  bool _gone = false;

  void take(String path, Filled f) {
    if (say.text.trim().isNotEmpty) {
      offered = (path, f);
    } else {
      _put(path, f);
    }
    notifyListeners();
  }

  void _put(String path, Filled f, {String before = ''}) {
    offered = null;
    _held = true;
    inside = true;
    hidden = f.hidden + (before.isEmpty ? 0 : hidden);
    if (path.isNotEmpty) folder.text = path;
    _box(before.isEmpty ? f.prompt : '$before\n\n${f.prompt}');
  }

  void _box(String s) => say.value = TextEditingValue(
    text: s,
    selection: TextSelection.collapsed(offset: s.length),
  );

  /// Under what stands there. Where it works stays as it was said there.
  void add() {
    final f = offered!.$2, was = say.text.trimRight();
    if (!inside) _under = say.text;
    _put('', f, before: was);
    notifyListeners();
  }

  /// In place of what stands there, which is kept.
  void replace() {
    final (path, f) = offered!;
    // What is of outside itself is not kept as its person's.
    final was = inside ? _under : say.text;
    if (was != null && was.trim().isNotEmpty) {
      // What was put aside before and not taken back is not lost for it.
      aside = aside == null ? was : '$aside\n\n$was';
      if (_before == null) {
        final folder = this.folder.text, set = asItWas?.call();
        _before = (
          path,
          () {
            this.folder.text = folder;
            set?.call();
          },
        );
      } else {
        _before = (path, _before!.$2);
      }
    }
    _under = null;
    _put(path, f);
    notifyListeners();
  }

  void ignore() {
    offered = null;
    notifyListeners();
  }

  /// The box is empty again; or has its person's words, where they were. What they have written
  /// meanwhile is put aside for it.
  void clear() {
    final under = inside ? _under : null, now = say.text;
    final String back;
    if (under != null) {
      back = under;
    } else {
      back = aside ?? '';
      aside = !inside && now.trim().isNotEmpty ? now : null;
      // Another folder that was named since is meant.
      if (_before case (final path, final again) when folder.text == path) again();
      _before = null;
    }
    _out();
    _stood.remove(back.hashCode);
    _box(back);
    notifyListeners();
  }

  /// It has been in sight long enough to be meant.
  void seen() {
    if (_gone || !_held) return;
    _held = false;
    notifyListeners();
  }

  void _out() {
    inside = false;
    hidden = 0;
    _held = false;
    _under = null;
  }

  /// Sent or taken out by hand, nothing of outside is left. Undone, it is there again, and as new.
  void _written() {
    final now = say.text;
    if (now.isEmpty) {
      if (!inside) return;
      _out();
    } else if (inside) {
      if (_stood.length >= _most) _stood.remove(_stood.first);
      _stood.add(now.hashCode);
      return;
    } else if (_stood.contains(now.hashCode)) {
      inside = true;
      _held = true;
    } else {
      return;
    }
    notifyListeners();
  }

  /// With the box, whose listeners go with it.
  @override
  void dispose() {
    _gone = true;
    super.dispose();
  }
}

/// Over the words: where they are from, and what can be done with those that came meanwhile.
class HandedNote extends StatefulWidget {
  const HandedNote(this.handed, {super.key, this.busy = false});
  final Handed handed;

  /// What stands in the box is being sent: it is not changed meanwhile.
  final bool busy;

  /// Whether there is anything to say.
  static bool of(Handed h) => h.inside || h.offered != null || h.aside != null;
  @override
  State<HandedNote> createState() => _HandedNoteState();
}

class _HandedNoteState extends State<HandedNote> with WidgetsBindingObserver {
  Handed get h => widget.handed;
  Timer? _sight;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    h.addListener(_look);
    _look();
  }

  /// Seen only while the window has its person's attention.
  void _look() {
    final here = switch (WidgetsBinding.instance.lifecycleState) {
      null || AppLifecycleState.resumed => true,
      _ => false,
    };
    if (!h.held || !here) {
      _sight?.cancel();
      _sight = null;
    } else {
      _sight ??= Timer(AxMotion.settle, () {
        _sight = null;
        h.seen();
      });
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) => _look();

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    h.removeListener(_look);
    _sight?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final offered = h.offered, n = h.hidden, empty = h.say.text.trim().isEmpty;
    final (String words, String? more, List<(String, VoidCallback)> keys) = offered != null
        ? (
            'More was handed in from outside, for ${folderName(offered.$1)}.',
            oneLine(literal(cutTo(offered.$2.prompt, 400)), 160),
            [
              if (empty)
                ('Fill it in', h.replace)
              else ...[
                ('Add to mine', h.add),
                (h.inside ? 'Replace it' : 'Put mine aside', h.replace),
              ],
              ('Ignore', h.ignore),
            ],
          )
        : h.inside
        ? (
            'Filled in from outside. Read it before you send it.',
            n == 0
                ? null
                : '$n ${n == 1 ? 'character that cannot be seen was' : 'characters that cannot be seen were'} taken out.',
            [(h.hasMine ? 'Back to mine' : 'Clear', h.clear)],
          )
        : ('What you had written is kept.', null, [('Back to mine', h.clear)]);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.edge, 10, 9, 9),
          child: Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 12,
            runSpacing: 6,
            children: [
              Semantics(
                liveRegion: true,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(words, style: t.type.labelStrong),
                    if (more != null)
                      Text(
                        more,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: t.type.label.ink(c.ink3),
                      ),
                  ],
                ),
              ),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  for (final (i, (label, f)) in keys.indexed) ...[
                    if (i > 0) const SizedBox(width: 6),
                    Flexible(
                      child: AxButton(
                        label: label,
                        tone: keys.length > 1 && i < keys.length - 1 ? AxTone.key : AxTone.quiet,
                        onPressed: widget.busy ? null : f,
                      ),
                    ),
                  ],
                ],
              ),
            ],
          ),
        ),
        const Padding(
          padding: EdgeInsets.symmetric(horizontal: AxSpace.edge),
          child: Hairline(),
        ),
      ],
    );
  }
}
