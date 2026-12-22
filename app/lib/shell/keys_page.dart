import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../patterns/session_panel.dart';
import '../ui/commands.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/keymap.dart';
import '../ui/prefs.dart';
import '../ui/press.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';

/// Where a command stands in the list. What is new and not named here is of the window.
String keyGroupOf(Command c) => switch (c) {
  Command.start ||
  Command.find ||
  Command.goToFile ||
  Command.searchFiles ||
  Command.accounts ||
  Command.settings ||
  Command.next ||
  Command.previous ||
  Command.rename ||
  Command.undo ||
  Command.request ||
  Command.area ||
  Command.areaBack => 'Going',
  Command.findHere || Command.askedBefore || Command.askedNext || Command.stop => 'Conversation',
  Command.model || Command.access || Command.allow || Command.deny || Command.suggest => 'Agents',
  _ when c.ofTerminal => 'Terminal',
  _ => 'View',
};

/// The keys of the window, to be looked up and changed.
class KeysPart extends StatefulWidget {
  const KeysPart({super.key, this.open = false});

  /// As it comes, it is put away.
  final bool open;
  @override
  State<KeysPart> createState() => _KeysPartState();
}

class _KeysPartState extends State<KeysPart> {
  late bool _open = widget.open;
  final _words = TextEditingController();

  /// Looked for by pressing it.
  bool _seeking = false;
  KeyChord? _by;

  /// What is being changed, whether by one more key, and what was pressed for it that another has.
  Command? _of;
  bool _another = false;
  KeyChord? _asked;
  String? _no;

  final _yes = FocusNode(debugLabel: 'use it here');

  /// What came of it, for who does not see the row.
  String _said = '';

  @override
  void initState() {
    super.initState();
    _words.addListener(() => setState(() {}));
  }

  @override
  void dispose() {
    _words.dispose();
    _yes.dispose();
    super.dispose();
  }

  void _set(Keymap m, String said) {
    final all = PrefsScope.maybeOf(context);
    all?.value = all.value.copyWith(keys: m);
    setState(() => _said = said);
    _begin(null);
  }

  void _begin(Command? c, {bool another = false}) => setState(() {
    _of = c;
    _another = another;
    _asked = null;
    _no = null;
    if (c != null) _said = '';
  });

  void _pressed(Keymap m, Command c, KeyChord k) {
    final no = Keymap.refused(c, k), who = m.holder(k);
    if (no != null) {
      setState(() {
        _asked = null;
        _no = '${k.label}: $no';
      });
    } else if (who != null && who != c) {
      setState(() {
        _asked = k;
        _no = null;
      });
      // Where the keys were pressed is gone, and the answer is a key away.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _asked != null) _yes.requestFocus();
      });
    } else {
      _take(m, c, k);
    }
  }

  void _take(Keymap m, Command c, KeyChord k) =>
      _set(m.take(c, k, another: _another), '${c.label}: ${k.label}');

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, m = Keymap.of(context);
    final words = _words.text.toLowerCase().split(' ').where((w) => w.isNotEmpty);
    final all = [
      for (final x in Command.values)
        if (_by == null ? words.every(x.label.toLowerCase().contains) : m.holder(_by!) == x) x,
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PanelHeading(
          'Keys',
          null,
          folded: !_open,
          onFold: () => setState(() {
            _open = !_open;
            _begin(null);
          }),
        ),
        if (_open) ...[
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: AxSpace.card),
            child: Row(
              children: [
                Expanded(child: _seek(t)),
                const SizedBox(width: 8),
                if (_seeking || _by != null)
                  AxButton(
                    label: 'Show all',
                    onPressed: () => setState(() {
                      _seeking = false;
                      _by = null;
                    }),
                  )
                else
                  AxButton(
                    label: 'Find by keys',
                    onPressed: () => setState(() {
                      _seeking = true;
                      _words.clear();
                    }),
                  ),
              ],
            ),
          ),
          const SizedBox(height: 4),
          Semantics(
            liveRegion: true,
            label: _said,
            child: all.isEmpty
                ? Padding(
                    padding: const EdgeInsets.fromLTRB(AxSpace.card, 8, AxSpace.card, 4),
                    child: Text(
                      _by == null
                          ? 'No results'
                          : '${_by!.label}: ${Keymap.elsewhere(_by!) ?? 'Nothing uses it.'}',
                      style: t.type.label.ink(c.ink3),
                    ),
                  )
                : const SizedBox(height: 1),
          ),
          for (final g in const ['Going', 'Conversation', 'Agents', 'View'])
            if (all.where((x) => keyGroupOf(x) == g).toList() case final of when of.isNotEmpty)
              PanelGroup(g, null, [
                for (final x in of) ...[_row(t, m, x), if (_of == x) _change(t, m, x)],
              ]),
          if (!m.isUsual)
            Padding(
              padding: const EdgeInsets.fromLTRB(AxSpace.card, 6, AxSpace.card, 4),
              child: Align(
                alignment: Alignment.centerLeft,
                child: AxButton(
                  label: 'Reset all keys',
                  onPressed: () => _set(m.allUsual(), 'All keys are as they come'),
                ),
              ),
            ),
        ],
      ],
    );
  }

  Widget _seek(AxTheme t) => _seeking
      ? KeyRecorder(
          label: 'Find by keys',
          words: 'Press keys to see what they do',
          onChord: (k) => setState(() {
            _seeking = false;
            _by = k;
          }),
          onLeave: () => setState(() => _seeking = false),
        )
      : _by != null
      ? Align(alignment: Alignment.centerLeft, child: Keys(_by!.label))
      : AxField(
          label: 'Search keys',
          placeholder: 'Search keys',
          controller: _words,
          leading: AxGlyph(AxIcon.search, color: t.colors.ink3),
        );

  /// A command and its keys. It is pressed to change them.
  Widget _row(AxTheme t, Keymap m, Command x) {
    final c = t.colors, keys = m.keysOf(x), usual = Keymap.usualOf(x);
    final own = usual != null && keys.any((k) => k.label == usual);
    final note = own
        ? null
        : m.changed(x)
        ? (usual == null ? 'Comes without a key' : 'Comes with $usual')
        : switch (m.instead(x)) {
            final who? => '$usual is used by ${who.label}',
            null => null,
          };
    return Pressable(
      key: ValueKey(x),
      label: '${x.label}: ${keys.isEmpty ? 'no key' : keys.map((k) => k.label).join(', ')}',
      hint: note,
      expanded: _of == x,
      onPressed: () => _begin(_of == x ? null : x),
      builder: (context, s) => Padding(
        // Clear of the corners of the card.
        padding: const EdgeInsets.symmetric(horizontal: 4),
        child: Ground(
          _of == x
              ? c.selected
              : s.hovered
              ? c.hover
              : null,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: AxSpace.card - 4, vertical: 5),
            child: Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(x.label, style: t.type.ui),
                      if (note != null) Text(note, style: t.type.small.ink(c.ink3)),
                    ],
                  ),
                ),
                const SizedBox(width: 16),
                if (keys.isEmpty)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 2),
                    child: Text('None', style: t.type.label.ink(c.ink3)),
                  ),
                if (keys.isNotEmpty)
                  Flexible(
                    child: Align(
                      alignment: Alignment.centerRight,
                      heightFactor: 1,
                      child: Wrap(
                        spacing: 6,
                        runSpacing: 4,
                        alignment: WrapAlignment.end,
                        children: [for (final k in keys) Keys(k.label)],
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// Under its row: what is pressed next, and what else can be done.
  Widget _change(AxTheme t, Keymap m, Command x) {
    final c = t.colors, keys = m.keysOf(x);
    return GivesFocusBack(
      key: ValueKey((x, 'change')),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(AxSpace.card, 8, AxSpace.card, 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (_asked case final k?) ...[
              Semantics(
                liveRegion: true,
                child: Text(
                  '${k.label} is used by ${m.holder(k)?.label}. Use it here instead?',
                  style: t.type.ui,
                ),
              ),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                children: [
                  AxButton(
                    label: 'Use it here',
                    tone: AxTone.primary,
                    focusNode: _yes,
                    onPressed: () => _take(m, x, k),
                  ),
                  AxButton(
                    label: 'Cancel',
                    tone: AxTone.quiet,
                    onPressed: () => _begin(x, another: _another),
                  ),
                ],
              ),
            ] else ...[
              KeyRecorder(
                key: ValueKey((x, _another)),
                label: 'New keys for ${x.label}',
                words: _another ? 'Press one more for it' : 'Press the new keys',
                onChord: (k) => _pressed(m, x, k),
                onLeave: () => _begin(null),
              ),
              if (_no case final no?)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Semantics(
                    liveRegion: true,
                    child: Text(no, style: t.type.label.ink(c.faultText)),
                  ),
                ),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                children: [
                  if (keys.isNotEmpty && keys.length < Keymap.most && !_another)
                    AxButton(label: 'Add another', onPressed: () => _begin(x, another: true)),
                  for (final k in keys)
                    AxButton(
                      label: 'Remove ${k.label}',
                      onPressed: () => _set(m.drop(x, k), '${x.label}: ${k.label} removed'),
                    ),
                  if (m.changed(x))
                    AxButton(
                      label: 'Reset',
                      onPressed: () => _set(m.usual(x), '${x.label} is as it comes'),
                    ),
                  AxButton(label: 'Cancel', tone: AxTone.quiet, onPressed: () => _begin(null)),
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// Keys as they are written in the list: a veil, like a tag.
class Keys extends StatelessWidget {
  const Keys(this.label, {super.key});
  final String label;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Surface(
      c.ghost,
      radius: AxRadius.tick,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AxSpace.chip + 1, vertical: 2),
        child: Text(label, style: t.type.label.ink(c.ink2)),
      ),
    );
  }
}

/// Takes the next keys that are pressed, before the window does. Escape leaves, Tab goes on.
class KeyRecorder extends StatefulWidget {
  const KeyRecorder({
    required this.label,
    required this.words,
    required this.onChord,
    required this.onLeave,
    super.key,
  });
  final String label, words;
  final ValueChanged<KeyChord> onChord;
  final VoidCallback onLeave;
  @override
  State<KeyRecorder> createState() => _KeyRecorderState();
}

class _KeyRecorderState extends State<KeyRecorder> {
  final _focus = FocusNode(debugLabel: 'keys');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent e) {
    final k = HardwareKeyboard.instance;
    // What is held so far is shown.
    setState(() {});
    final bare = !k.isControlPressed && !k.isMetaPressed && !k.isAltPressed;
    if (bare && e.logicalKey == LogicalKeyboardKey.tab) return KeyEventResult.ignored;
    if (bare && e is KeyDownEvent && e.logicalKey == LogicalKeyboardKey.escape) {
      widget.onLeave();
    } else if (KeyChord.of(e) case final chord?) {
      widget.onChord(chord);
    }
    return KeyEventResult.handled;
  }

  String get _held {
    final k = HardwareKeyboard.instance, mac = Command.isMac;
    final all = [
      if (k.isControlPressed) mac ? '⌃' : 'Ctrl',
      if (k.isAltPressed) mac ? '⌥' : 'Alt',
      if (k.isShiftPressed) mac ? '⇧' : 'Shift',
      if (mac && k.isMetaPressed) '⌘',
    ];
    return all.isEmpty ? '' : '${all.join(mac ? '' : '+')}…';
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return OwnKeys(
      (_) => true,
      child: Focus(
        focusNode: _focus,
        onKeyEvent: _key,
        onFocusChange: (_) => setState(() {}),
        child: Semantics(
          container: true,
          focusable: true,
          focused: _focus.hasFocus,
          label: widget.label,
          hint: '${widget.words}. Escape cancels.',
          onTap: _focus.requestFocus,
          excludeSemantics: true,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: _focus.requestFocus,
            child: Surface(
              c.track,
              radius: AxRadius.key,
              ring: _focus.hasFocus ? c.focus : null,
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: t.density.control + 2),
                child: Padding(
                  padding: EdgeInsets.symmetric(horizontal: t.density.pad - 1, vertical: 6),
                  child: _focus.hasFocus && _held.isNotEmpty
                      ? Text(_held, style: t.type.ui)
                      : Text(widget.words, style: t.type.ui.ink(c.ink3)),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
