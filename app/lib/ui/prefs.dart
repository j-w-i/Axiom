import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'keymap.dart';
import 'tokens.dart';

enum Look { system, light, dark }

/// How a person is told of something outside the window.
enum Tell { off, quiet, sound }

/// What a person chose about the window.
@immutable
class Prefs {
  const Prefs({
    this.look = Look.system,
    this.text = 1,
    this.zoom = 1,
    this.density = AxDensity.regular,
    this.code = '',
    this.enterSends = true,
    this.afterTurn = false,
    this.keepDrafts = true,
    this.harnesses = false,
    this.favourites = const [],
    this.hidden = const [],
    this.used = const [],
    this.diffSide = false,
    this.diffSpace = true,
    this.diffWrap = false,
    this.keys = const Keymap(),
    this.tellNeeds = Tell.quiet,
    this.tellDone = Tell.off,
    this.tellNames = false,
  });

  /// Whatever is not known is as it comes: an older or a newer Axiom may have written it.
  factory Prefs.decode(Object? j) {
    if (j is! Map) return const Prefs();
    T of<T extends Enum>(List<T> all, Object? v, T or) =>
        all.where((e) => e.name == v).firstOrNull ?? or;
    double at(List<double> all, Object? v) =>
        v is num && all.contains(v.toDouble()) ? v.toDouble() : 1;
    List<String> names(Object? v, int most) => v is! List
        ? const []
        : [
            for (final s in v.take(most))
              if (s is String && s.isNotEmpty && s.length <= 700) s,
          ];
    return Prefs(
      look: of(Look.values, j['look'], Look.system),
      text: at(sizes, j['text']),
      zoom: at(zooms, j['zoom']),
      density: of(AxDensity.values, j['density'], AxDensity.regular),
      code: j['code'] is String ? family(j['code'] as String) : '',
      enterSends: j['enterSends'] is bool ? j['enterSends'] as bool : true,
      keepDrafts: j['keepDrafts'] is! bool || j['keepDrafts'] as bool,
      afterTurn: j['afterTurn'] is bool && j['afterTurn'] as bool,
      harnesses: j['harnesses'] is bool && j['harnesses'] as bool,
      favourites: names(j['favourites'], most),
      hidden: names(j['hidden'], most),
      used: names(j['used'], lately),
      diffSide: j['diffSide'] is bool && j['diffSide'] as bool,
      diffSpace: j['diffSpace'] is! bool || j['diffSpace'] as bool,
      diffWrap: j['diffWrap'] is bool && j['diffWrap'] as bool,
      keys: Keymap.decode(j['keys']),
      tellNeeds: of(Tell.values, j['tellNeeds'], Tell.quiet),
      tellDone: of(Tell.values, j['tellDone'], Tell.off),
      tellNames: j['tellNames'] is bool && j['tellNames'] as bool,
    );
  }

  final Look look;

  /// How large text is, beside what the system says.
  final double text;
  static const sizes = [.85, 1.0, 1.15, 1.3, 1.5, 1.75, 2.0];

  /// How large everything is.
  final double zoom;
  static const zooms = [.8, .9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
  final AxDensity density;

  /// The family of code, diffs, paths and commands; empty: the one that is shipped.
  final String code;

  /// What can be a family's name.
  static String family(String s) {
    final name = s.trim();
    return name.length > 100 || name.contains(RegExp(r'[\x00-\x1f\x7f]')) ? '' : name;
  }

  /// Enter sends and Shift+Enter breaks the line; or Enter breaks it, and with Control or Command it
  /// sends.
  final bool enterSends;

  /// What is said to an agent at work is told it after its turn, and not as soon as it can hear it.
  final bool afterTurn;

  /// What is written and not sent outlives the window.
  final bool keepDrafts;

  /// The harness is a choice of its own, beside the model.
  final bool harnesses;

  /// Models, by the names they are kept by: those that come first, those that are not offered, and
  /// those that were chosen last.
  final List<String> favourites, hidden, used;
  static const most = 200, lately = 12;

  /// How changes are looked at: two sides where there is room, white space that counts, long lines
  /// that go on.
  final bool diffSide, diffSpace, diffWrap;

  /// Which keys do what.
  final Keymap keys;

  /// Outside the window: that an agent needs them, that one has finished, and whether a session is
  /// named by its title there, which often begins as what was asked.
  final Tell tellNeeds, tellDone;
  final bool tellNames;

  /// One has been chosen.
  Prefs using(String model) =>
      copyWith(used: [model, ...used.where((m) => m != model)].take(lately).toList());

  /// How one is offered from now on.
  Prefs offering(String model, {bool favourite = false, bool hide = false}) {
    List<String> with_(List<String> all, bool has) =>
        [if (has) model, ...all.where((m) => m != model)].take(most).toList();
    return copyWith(favourites: with_(favourites, favourite), hidden: with_(hidden, hide));
  }

  Prefs copyWith({
    Look? look,
    double? text,
    double? zoom,
    AxDensity? density,
    String? code,
    bool? enterSends,
    bool? afterTurn,
    bool? keepDrafts,
    bool? harnesses,
    List<String>? favourites,
    List<String>? hidden,
    List<String>? used,
    bool? diffSide,
    bool? diffSpace,
    bool? diffWrap,
    Keymap? keys,
    Tell? tellNeeds,
    Tell? tellDone,
    bool? tellNames,
  }) => Prefs(
    look: look ?? this.look,
    text: text ?? this.text,
    zoom: zoom ?? this.zoom,
    density: density ?? this.density,
    code: code ?? this.code,
    enterSends: enterSends ?? this.enterSends,
    afterTurn: afterTurn ?? this.afterTurn,
    keepDrafts: keepDrafts ?? this.keepDrafts,
    harnesses: harnesses ?? this.harnesses,
    favourites: favourites ?? this.favourites,
    hidden: hidden ?? this.hidden,
    used: used ?? this.used,
    diffSide: diffSide ?? this.diffSide,
    diffSpace: diffSpace ?? this.diffSpace,
    diffWrap: diffWrap ?? this.diffWrap,
    keys: keys ?? this.keys,
    tellNeeds: tellNeeds ?? this.tellNeeds,
    tellDone: tellDone ?? this.tellDone,
    tellNames: tellNames ?? this.tellNames,
  );

  /// The next one up or down, as far as there is one.
  Prefs sized(int by) => copyWith(text: _by(sizes, text, by));
  Prefs zoomed(int by) => copyWith(zoom: _by(zooms, zoom, by));
  static double _by(List<double> all, double v, int by) =>
      all[(all.indexOf(v) + by).clamp(0, all.length - 1)];

  Map<String, Object> encode() => {
    'look': look.name,
    'text': text,
    'zoom': zoom,
    'density': density.name,
    'code': code,
    'enterSends': enterSends,
    'afterTurn': afterTurn,
    'keepDrafts': keepDrafts,
    'harnesses': harnesses,
    'favourites': favourites,
    'hidden': hidden,
    'used': used,
    'diffSide': diffSide,
    'diffSpace': diffSpace,
    'diffWrap': diffWrap,
    if (keys != const Keymap()) 'keys': keys.encode(),
    'tellNeeds': tellNeeds.name,
    'tellDone': tellDone.name,
    'tellNames': tellNames,
  };

  @override
  bool operator ==(Object other) =>
      other is Prefs &&
      other.look == look &&
      other.text == text &&
      other.zoom == zoom &&
      other.density == density &&
      other.code == code &&
      other.enterSends == enterSends &&
      other.afterTurn == afterTurn &&
      other.keepDrafts == keepDrafts &&
      other.harnesses == harnesses &&
      listEquals(other.favourites, favourites) &&
      listEquals(other.hidden, hidden) &&
      listEquals(other.used, used) &&
      other.diffSide == diffSide &&
      other.diffSpace == diffSpace &&
      other.diffWrap == diffWrap &&
      other.keys == keys &&
      other.tellNeeds == tellNeeds &&
      other.tellDone == tellDone &&
      other.tellNames == tellNames;
  @override
  int get hashCode => Object.hash(
    look,
    text,
    zoom,
    density,
    code,
    enterSends,
    afterTurn,
    keepDrafts,
    harnesses,
    Object.hashAll(favourites),
    Object.hashAll(hidden),
    Object.hashAll(used),
    diffSide,
    diffSpace,
    diffWrap,
    keys,
    tellNeeds,
    tellDone,
    tellNames,
  );
}

/// Where they can be changed from anywhere in the window.
class PrefsScope extends InheritedNotifier<ValueNotifier<Prefs>> {
  const PrefsScope(ValueNotifier<Prefs> prefs, {required super.child, super.key})
    : super(notifier: prefs);
  static Prefs of(BuildContext c) =>
      c.dependOnInheritedWidgetOfExactType<PrefsScope>()?.notifier?.value ?? const Prefs();
  static ValueNotifier<Prefs>? maybeOf(BuildContext c) =>
      c.getInheritedWidgetOfExactType<PrefsScope>()?.notifier;
}
