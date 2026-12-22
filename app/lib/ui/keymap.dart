import 'dart:collection';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'commands.dart';
import 'prefs.dart';

/// Keys that are pressed together. [main] is Command on macOS and Control elsewhere; [control] is
/// Control on every system.
@immutable
class KeyChord {
  const KeyChord(
    this.key, {
    this.main = false,
    this.control = false,
    this.alt = false,
    this.shift = false,
  });
  final LogicalKeyboardKey key;
  final bool main, control, alt, shift;

  /// What is held down with others, and never the last of them.
  static final _held = {
    LogicalKeyboardKey.shift,
    LogicalKeyboardKey.shiftLeft,
    LogicalKeyboardKey.shiftRight,
    LogicalKeyboardKey.control,
    LogicalKeyboardKey.controlLeft,
    LogicalKeyboardKey.controlRight,
    LogicalKeyboardKey.alt,
    LogicalKeyboardKey.altLeft,
    LogicalKeyboardKey.altRight,
    LogicalKeyboardKey.altGraph,
    LogicalKeyboardKey.meta,
    LogicalKeyboardKey.metaLeft,
    LogicalKeyboardKey.metaRight,
    LogicalKeyboardKey.capsLock,
    LogicalKeyboardKey.fn,
  };

  /// What was pressed; null: nothing the window could take. A key that is held down is pressed once.
  static KeyChord? of(KeyEvent e) {
    final k = HardwareKeyboard.instance;
    // AltGr types characters, and on Windows it comes with Control.
    if (e is! KeyDownEvent || k.isLogicalKeyPressed(LogicalKeyboardKey.altGraph)) return null;
    if (_held.contains(e.logicalKey) || e.logicalKey.keyId == 0) return null;
    final mac = Command.isMac;
    // The system's own key.
    if (!mac && k.isMetaPressed) return null;
    return KeyChord(
      mac && k.isAltPressed ? _under(e) : e.logicalKey,
      main: mac ? k.isMetaPressed : k.isControlPressed,
      control: mac && k.isControlPressed,
      alt: k.isAltPressed,
      shift: k.isShiftPressed,
    );
  }

  /// Option types other characters: then the key is known by where it is.
  static LogicalKeyboardKey _under(KeyEvent e) {
    final id = e.logicalKey.keyId, at = e.physicalKey.usbHidUsage;
    final plain = id >= 0x61 && id <= 0x7A || id >= 0x30 && id <= 0x39 || id > 0x10FFFF;
    if (plain) return e.logicalKey;
    return switch (at) {
      >= 0x70004 && <= 0x7001D => LogicalKeyboardKey(0x61 + at - 0x70004),
      >= 0x7001E && <= 0x70026 => LogicalKeyboardKey(0x31 + at - 0x7001E),
      0x70027 => LogicalKeyboardKey.digit0,
      _ => e.logicalKey,
    };
  }

  /// As this system has it: elsewhere than on macOS the main key is Control, and plus is plus with
  /// Shift or without.
  KeyChord get _here => KeyChord(
    key,
    main: main || !Command.isMac && control,
    control: Command.isMac && control,
    alt: alt,
    shift: shift && key != LogicalKeyboardKey.add,
  );
  bool same(KeyChord o) => _here == o._here;

  /// How many are held with it.
  int get _with {
    final h = _here;
    return [h.main, h.control, h.alt, h.shift].where((x) => x).length;
  }

  bool get _function =>
      key.keyId >= LogicalKeyboardKey.f1.keyId && key.keyId <= LogicalKeyboardKey.f24.keyId;

  /// As it is written beside what it does.
  String get label {
    final h = _here, name = Command.nameOf(key);
    return Command.isMac
        ? [if (h.control) '⌃', if (alt) '⌥', if (h.shift) '⇧', if (h.main) '⌘', name].join()
        : [if (h.main) 'Ctrl', if (alt) 'Alt', if (h.shift) 'Shift', name].join('+');
  }

  static final _names = {
    'plus': LogicalKeyboardKey.add,
    'space': LogicalKeyboardKey.space,
    'tab': LogicalKeyboardKey.tab,
    'up': LogicalKeyboardKey.arrowUp,
    'down': LogicalKeyboardKey.arrowDown,
    'left': LogicalKeyboardKey.arrowLeft,
    'right': LogicalKeyboardKey.arrowRight,
    'pageup': LogicalKeyboardKey.pageUp,
    'pagedown': LogicalKeyboardKey.pageDown,
    'home': LogicalKeyboardKey.home,
    'end': LogicalKeyboardKey.end,
    'insert': LogicalKeyboardKey.insert,
    'numadd': LogicalKeyboardKey.numpadAdd,
    'numsubtract': LogicalKeyboardKey.numpadSubtract,
    for (var i = 0; i < 24; i++) 'f${i + 1}': LogicalKeyboardKey(LogicalKeyboardKey.f1.keyId + i),
    for (var i = 0; i < 10; i++) 'num$i': LogicalKeyboardKey(LogicalKeyboardKey.numpad0.keyId + i),
  };

  /// What of the keyboard has a name here: a character, or one of the names above.
  static String? _nameOf(LogicalKeyboardKey k) {
    for (final MapEntry(key: name, value: v) in _names.entries) {
      if (v == k) return name;
    }
    final id = k.keyId;
    return id > 0x20 && id != 0x7F && id <= 0x10FFFF ? String.fromCharCode(id) : null;
  }

  /// Whether it can be written down.
  bool get known => _nameOf(key) != null;

  /// As text, the same on every system: `main+shift+k`.
  String encode() => [
    if (main) 'main',
    if (control) 'control',
    if (alt) 'alt',
    if (shift) 'shift',
    _nameOf(key) ?? '',
  ].join('+');

  /// Null: it is none that is known here.
  static KeyChord? decode(String s) {
    if (s.length > 64) return null;
    final all = s.split('+'), name = all.removeLast();
    if (all.any((m) => !const ['main', 'control', 'alt', 'shift'].contains(m))) return null;
    if (all.toSet().length != all.length) return null;
    // A letter is the same one however it was written: Shift is said.
    final one = name.toLowerCase().runes.toList();
    final key =
        _names[name] ??
        (one.length == 1 && one.single > 0x20 && one.single != 0x7F
            ? LogicalKeyboardKey(one.single)
            : null);
    if (key == null) return null;
    return KeyChord(
      key,
      main: all.contains('main'),
      control: all.contains('control'),
      alt: all.contains('alt'),
      shift: all.contains('shift'),
    );
  }

  @override
  bool operator ==(Object other) =>
      other is KeyChord &&
      other.key == key &&
      other.main == main &&
      other.control == control &&
      other.alt == alt &&
      other.shift == shift;
  @override
  int get hashCode => Object.hash(key, main, control, alt, shift);
  @override
  String toString() => encode();
}

/// Which keys do what: as they come, and what its person has changed. What was chosen goes before
/// what came with Axiom, so a command that is new later takes nobody's key away.
@immutable
class Keymap {
  const Keymap([this._own = const {}, this._kept = const {}]);

  /// Only what differs; without any: it has no key.
  final Map<Command, List<KeyChord>> _own;

  /// What another Axiom wrote and is not known here. It is written again as it was.
  final Map<String, List<String>> _kept;

  /// So many keys are shown for a command, and no more are taken.
  static const most = 2;
  static const _entries = 200, _each = 8;

  static final Map<Command, List<KeyChord>> _usual = {
    for (final c in Command.values)
      c: [
        for (final k in [?c.key, ...c.also])
          for (final shift in c.eitherShift ? const [false, true] : [c.shift])
            KeyChord(k, main: !c.bare && !c.control, control: c.control, shift: shift),
      ],
  };

  static Keymap of(BuildContext context) => PrefsScope.of(context).keys;

  static bool _has(Iterable<KeyChord> all, KeyChord k) => all.any(k.same);
  bool _taken(KeyChord k) => _own.values.any((all) => _has(all, k));

  /// All that does it now.
  List<KeyChord> _all(Command c) => _own[c] ?? _usual[c]!.where((k) => !_taken(k)).toList();

  /// Its keys as they are shown: of what a keyboard has at several places, the first.
  List<KeyChord> keysOf(Command c) {
    final usual = _usual[c]!, all = _all(c);
    final first = all.where((k) => _has(usual, k)).firstOrNull;
    return [
      for (final k in all)
        if (identical(k, first) || !_has(usual, k)) k,
    ];
  }

  /// As it is written beside what it does; null if it has none.
  String? labelOf(Command c) => keysOf(c).firstOrNull?.label;

  /// As it comes.
  static String? usualOf(Command c) => _usual[c]!.firstOrNull?.label;

  bool changed(Command c) => _own.containsKey(c) || _kept.containsKey(c.name);
  bool get isUsual => !Command.values.any(changed);

  /// Who has the key that [c] comes with, if it is another one.
  Command? instead(Command c) {
    final k = _usual[c]!.firstOrNull, who = k == null ? null : holder(k);
    return who == c || _own.containsKey(c) ? null : who;
  }

  /// What a chord does; null: nothing.
  Command? holder(KeyChord k) {
    for (final MapEntry(key: c, value: all) in _own.entries) {
      if (_has(all, k)) return c;
    }
    for (final c in Command.values) {
      if (!_own.containsKey(c) && _has(_usual[c]!, k)) return c;
    }
    return null;
  }

  /// What was pressed; null: none of these.
  Command? pressed(KeyEvent e) {
    final k = KeyChord.of(e);
    return k == null ? null : holder(k);
  }

  static int? _digit(LogicalKeyboardKey k) {
    final at = k.keyId - LogicalKeyboardKey.digit0.keyId;
    return at >= 1 && at <= 9 ? at : null;
  }

  /// The session at a place in the list, from 1; null: none of these. It is no command and stays.
  static int? place(KeyEvent e) {
    final k = KeyChord.of(e);
    return k != null && k.main && !k.control && !k.alt && !k.shift ? _digit(k.key) : null;
  }

  static final _moves = {
    LogicalKeyboardKey.enter,
    LogicalKeyboardKey.numpadEnter,
    LogicalKeyboardKey.tab,
    LogicalKeyboardKey.escape,
    LogicalKeyboardKey.arrowUp,
    LogicalKeyboardKey.arrowDown,
    LogicalKeyboardKey.arrowLeft,
    LogicalKeyboardKey.arrowRight,
    LogicalKeyboardKey.home,
    LogicalKeyboardKey.end,
    LogicalKeyboardKey.backspace,
    LogicalKeyboardKey.delete,
  };

  /// Why [k] cannot be had for [c]; null: it can.
  static String? refused(Command c, KeyChord k) {
    // A yes is not a slip of one finger.
    if ((c == Command.allow || c == Command.deny) && k._with < (k._function ? 1 : 2)) {
      return 'An answer takes two of ${Command.isMac ? '⌘, ⌃, ⌥ and ⇧' : 'Ctrl, Alt and Shift'}, '
          'or one with a function key.';
    }
    if (_has(_usual[c]!, k)) return null;
    // One that a command came with is free for another, but not where writing has it too.
    final free = _usual.values.any((all) => _has(all, k)) && !_writes(k);
    return free ? null : elsewhere(k);
  }

  static bool _one(KeyChord k, String letters) =>
      k.key.keyId > 0x20 &&
      k.key.keyId < 0x7F &&
      letters.contains(String.fromCharCode(k.key.keyId));

  /// Whoever writes has it: to copy, paste, select or undo.
  static bool _writes(KeyChord k) {
    final mac = Command.isMac, h = k._here;
    return h.main &&
        !h.control &&
        !h.alt &&
        (h.shift ? _one(k, mac ? 'z' : 'zcv') : _one(k, mac ? 'cxvza' : 'cxvzya'));
  }

  /// What has [k] where it is no command's; null: it is free.
  static String? elsewhere(KeyChord k) {
    final mac = Command.isMac, h = k._here;
    if (_moves.contains(k.key)) {
      return 'Enter, Tab, Escape, the arrows and what deletes keep what they do.';
    }
    if (!h.main && !h.control && !h.alt && !k._function) {
      return 'Hold ${mac ? '⌘, ⌃ or ⌥' : 'Ctrl or Alt'} with it, or take a function key.';
    }
    if (h.main && !h.control && !h.shift && _digit(k.key) != null) {
      return h.alt
          ? 'It runs a command of the folder, by its place.'
          : 'It goes to a session, by its place in the list.';
    }
    bool one(String letters) => _one(k, letters);
    final system = mac
        ? h.main && !h.control && (one('qwhm`') || k.key == LogicalKeyboardKey.space)
        : h.alt && !h.main && (k.key == LogicalKeyboardKey.f4 || k.key == LogicalKeyboardKey.space);
    if (system) return 'The system has it.';
    if (_writes(k)) return 'Writing has it: to copy, paste, select or undo.';
    return k.known ? null : 'This key has no name here. Take another.';
  }

  /// [k] does [c] from now on, and nothing else does; [another]: beside what does it now.
  Keymap take(Command c, KeyChord k, {bool another = false}) {
    if (refused(c, k) != null || another && keysOf(c).length >= most) return this;
    final all = [
      if (another)
        for (final x in _all(c))
          if (!x.same(k)) x,
      k,
    ];
    final own = {
      for (final MapEntry(:key, :value) in _own.entries)
        if (key != c) key: value.where((x) => !x.same(k)).toList(),
      c: all,
    };
    // What it comes with, asked for again, is no change.
    final usual = _usual[c]!;
    if (!another && usual.isNotEmpty && usual.first.same(k)) own.remove(c);
    return Keymap(own, _without(c));
  }

  Map<String, List<String>> _without(Command c) => {..._kept}..remove(c.name);

  /// Without this one of its keys.
  Keymap drop(Command c, KeyChord k) {
    final usual = _usual[c]!, both = _has(usual, k);
    return Keymap({
      ..._own,
      // What a keyboard has at several places goes together.
      c: _all(c).where((x) => both ? !_has(usual, x) : !x.same(k)).toList(),
    }, _without(c));
  }

  /// As it comes.
  Keymap usual(Command c) => Keymap({..._own}..remove(c), _without(c));

  /// All as they come. What another Axiom has is left to it.
  Keymap allUsual() =>
      Keymap(const {}, {..._kept}..removeWhere((k, _) => Command.values.any((c) => c.name == k)));

  Map<String, List<String>> encode() => {
    ..._kept,
    for (final MapEntry(key: c, value: all) in _own.entries)
      c.name: [for (final k in all) k.encode()],
  };

  /// What cannot be read here, or cannot be had, is as it comes, and is kept as it was written.
  factory Keymap.decode(Object? j) {
    if (j is! Map) return const Keymap();
    final own = <Command, List<KeyChord>>{}, kept = <String, List<String>>{};
    for (final MapEntry(key: name, value: v) in j.entries.take(_entries)) {
      if (name is! String || name.length > 64 || v is! List || v.length > _each) continue;
      final words = v.whereType<String>().where((s) => s.length <= 64).toList();
      if (words.length != v.length) continue;
      final c = Command.values.where((c) => c.name == name).firstOrNull;
      final all = words.map(KeyChord.decode).nonNulls.toList();
      final good =
          c != null &&
          all.length == words.length &&
          all.every((k) => refused(c, k) == null && !own.values.any((o) => _has(o, k)));
      good ? own[c] = all : kept[name] = words;
    }
    return own.isEmpty && kept.isEmpty ? const Keymap() : Keymap(own, kept);
  }

  String get _text => jsonEncode(SplayTreeMap<String, Object>.of(encode()));
  @override
  bool operator ==(Object other) =>
      other is Keymap && (identical(other, this) || other._text == _text);
  @override
  int get hashCode => _text.hashCode;
}

/// What has the keyboard and keys of its own: the window leaves it those [has] says yes to.
class OwnKeys extends InheritedWidget {
  const OwnKeys(this.has, {required super.child, super.key});
  final bool Function(KeyEvent) has;

  /// Whether what has the keyboard now keeps this one.
  static bool keep(KeyEvent e) {
    final at = FocusManager.instance.primaryFocus?.context;
    if (at == null || !at.mounted) return false;
    if (at.getInheritedWidgetOfExactType<OwnKeys>()?.has(e) ?? false) return true;
    // With Shift the arrows select what is written; where nothing is, they are free.
    final arrow =
        e.logicalKey == LogicalKeyboardKey.arrowUp || e.logicalKey == LogicalKeyboardKey.arrowDown;
    if (!arrow) return false;
    final box = at.findAncestorWidgetOfExactType<EditableText>();
    return box != null && box.controller.text.isNotEmpty;
  }

  static BuildContext? get _at => FocusManager.instance.primaryFocus?.context;

  /// Whether what has the keyboard now has keys of its own at all, as a terminal or a page has.
  static bool get taken => _at?.getInheritedWidgetOfExactType<OwnKeys>() != null;

  /// Or something is being written, which has an undo of its own.
  static bool get written => taken || _at?.findAncestorStateOfType<EditableTextState>() != null;

  @override
  bool updateShouldNotify(OwnKeys old) => false;
}
