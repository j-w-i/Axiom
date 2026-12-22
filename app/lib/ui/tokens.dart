/// Every visual constant in Axiom. Nothing outside this file names a colour, a duration or a spring
/// (test/ui/tokens_test.dart enforces it and checks contrast in both themes).
///
/// The language: near-neutral charcoal in a few tones, close to each other. What can be pressed or
/// written into is raised by a tone and soft light; what holds something is recessed by a tone. Nothing
/// is drawn round, and nothing is ruled off. Aqua only for what runs or has the keyboard.
library;

import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'marks.dart';

/// How one kind of surface is built. A surface is a role, not a colour (docs/design/system.md).
@immutable
class SurfaceSpec {
  const SurfaceSpec(
    this.fill, {
    this.border = const Color(0x00000000),
    this.lip = const Color(0x00000000),
    this.shadows = const [],
  });
  final Color fill;

  /// A hairline round it: in the light theme, and of what floats.
  final Color border;

  /// The light that falls on a raised part: strongest at its upper edge, gone before the lower.
  final Color lip;

  /// Soft, and never a line.
  final List<Shade> shadows;
}

/// A soft shade. [ground]: how light what it falls on is, so that its steps can be hidden.
@immutable
class Shade {
  const Shade(this.color, this.blur, this.y, this.ground);
  final Color color;
  final double blur, y, ground;
  double get sigma => blur * .5;
}

@immutable
class AxColors {
  const AxColors({
    required this.brightness,
    required this.ink1,
    required this.ink2,
    required this.ink3,
    required this.ink4,
    required this.onPrimary,
    required this.live,
    required this.liveText,
    required this.attention,
    required this.attentionText,
    required this.fault,
    required this.faultText,
    required this.done,
    required this.doneText,
    required this.idle,
    required this.focus,
    required this.selection,
    required this.hairline,
    required this.selected,
    required this.hover,
    required this.meterTrack,
    required this.meterFill,
    required this.chassis,
    required this.plate,
    required this.bay,
    required this.block,
    required this.track,
    required this.slab,
    required this.ghost,
    required this.field,
    required this.written,
    required this.canvas,
    required this.key,
    required this.keyHover,
    required this.keyDown,
    required this.primary,
    required this.primaryHover,
    required this.primaryDown,
    required this.overlay,
    required this.diffAdd,
    required this.diffRemove,
    required this.codePlain,
    required this.codeKeyword,
    required this.codeString,
    required this.codeCall,
    required this.codeType,
    required this.codeNumber,
    required this.codeComment,
    required this.codeInline,
    required this.codeTile,
    required this.services,
  });

  final Brightness brightness;

  /// Text, strongest to faintest. All pass 4.5:1 on every surface they are allowed on: [ink4] on the
  /// chassis and the bay only.
  final Color ink1, ink2, ink3, ink4;
  final Color onPrimary;

  /// States. The plain colour is for marks (3:1), `…Text` for words (4.5:1).
  final Color live, liveText, attention, attentionText, fault, faultText, done, doneText, idle;

  /// What is selected is filled with [selected], whoever it belongs to.
  final Color focus, selection, hairline, selected, hover, meterTrack, meterFill;
  final SurfaceSpec chassis, plate, bay, block;

  /// A trough; what is chosen in it or in a list; a key of little weight; what is written into.
  final SurfaceSpec track, slab, ghost, field;

  /// Where an agent is written to. What the window shows, on the chassis.
  final SurfaceSpec written, canvas;
  final SurfaceSpec key, keyHover, keyDown, primary, primaryHover, primaryDown;
  final SurfaceSpec overlay;
  final Color diffAdd, diffRemove;
  final Color codePlain, codeKeyword, codeString, codeCall, codeType, codeNumber, codeComment;

  /// Code among words: its ink, and the tile it stands on.
  final Color codeInline, codeTile;

  /// A service's hue, for its mark and its levels. Neutral marks have none.
  final Map<ServiceMark, Color> services;

  /// The hover of something that belongs to a service.
  Color tinted(Color? hue) =>
      hue == null ? hover : hue.withValues(alpha: brightness == Brightness.dark ? .11 : .10);

  static const dark = AxColors(
    brightness: Brightness.dark,
    ink1: Color(0xFFF1F2F4),
    ink2: Color(0xFFC4C7CC),
    ink3: Color(0xFFA4A8AF),
    ink4: Color(0xFF8E9299),
    onPrimary: Color(0xFF131417),
    live: Color(0xFF35C3F3),
    liveText: Color(0xFF86DCFB),
    attention: Color(0xFFE2AA52),
    attentionText: Color(0xFFEBB965),
    fault: Color(0xFFEE766E),
    faultText: Color(0xFFF49A92),
    done: Color(0xFF5FBD8B),
    doneText: Color(0xFF7ED3A6),
    idle: Color(0xFF8C9098),
    focus: Color(0xFF55CDF6),
    selection: Color(0x6620A9DB),
    hairline: Color(0x0DFFFFFF),
    selected: Color(0x12FFFFFF),
    hover: Color(0x0BFFFFFF),
    meterTrack: Color(0x1FFFFFFF),
    meterFill: Color(0xFFA8ACB4),
    chassis: SurfaceSpec(Color(0xFF131417)),
    bay: SurfaceSpec(Color(0xFF1A1B1E)),
    canvas: SurfaceSpec(Color(0xFF1A1B1E), shadows: [Shade(Color(0x33000000), 10, 2, .1)]),
    plate: SurfaceSpec(
      Color(0xFF242529),
      lip: Color(0x0BFFFFFF),
      shadows: [Shade(Color(0x29000000), 2, 1, .1), Shade(Color(0x1F000000), 14, 4, .1)],
    ),
    block: SurfaceSpec(Color(0xFF131417)),
    track: SurfaceSpec(Color(0xFF121316)),
    slab: SurfaceSpec(
      Color(0xFF2D2E33),
      lip: Color(0x0AFFFFFF),
      shadows: [Shade(Color(0x2E000000), 3, 1, .1)],
    ),
    ghost: SurfaceSpec(Color(0x0BFFFFFF)),
    field: SurfaceSpec(Color(0xFF242529)),
    written: SurfaceSpec(
      Color(0xFF27282C),
      lip: Color(0x12FFFFFF),
      shadows: [Shade(Color(0x33000000), 4, 1, .1), Shade(Color(0x42000000), 20, 5, .1)],
    ),
    key: SurfaceSpec(
      Color(0xFF303237),
      lip: Color(0x0CFFFFFF),
      shadows: [Shade(Color(0x2E000000), 3, 1, .1)],
    ),
    keyHover: SurfaceSpec(
      Color(0xFF393B41),
      lip: Color(0x17FFFFFF),
      shadows: [Shade(Color(0x2E000000), 3, 1, .1)],
    ),
    keyDown: SurfaceSpec(Color(0xFF212226)),
    primary: SurfaceSpec(Color(0xFFEDEEF0), shadows: [Shade(Color(0x2E000000), 3, 1, .1)]),
    primaryHover: SurfaceSpec(Color(0xFFFFFFFF), shadows: [Shade(Color(0x2E000000), 3, 1, .1)]),
    primaryDown: SurfaceSpec(Color(0xFFC9CBCF)),
    overlay: SurfaceSpec(
      Color(0xFF2A2B30),
      lip: Color(0x17FFFFFF),
      border: Color(0x0FFFFFFF),
      shadows: [Shade(Color(0x66000000), 48, 16, .1), Shade(Color(0x40000000), 8, 2, .1)],
    ),
    diffAdd: Color(0x264DB585),
    diffRemove: Color(0x2AE5645B),
    codePlain: Color(0xFFC9CCD2),
    codeKeyword: Color(0xFF8FB7E8),
    codeString: Color(0xFF9FD08E),
    codeCall: Color(0xFFECEDED),
    codeType: Color(0xFFD9AEE6),
    codeNumber: Color(0xFFEBBC72),
    codeComment: Color(0xFFA0A4AC),
    codeInline: Color(0xFFDADCE0),
    codeTile: Color(0xFF121316),
    services: {
      ServiceMark.anthropic: Color(0xFFE08A66),
      ServiceMark.claude: Color(0xFFE08A66),
      ServiceMark.claudecode: Color(0xFFE08A66),
      ServiceMark.openai: Color(0xFF4FC2A1),
      ServiceMark.codex: Color(0xFF4FC2A1),
      ServiceMark.gemini: Color(0xFF8F9BFF),
      ServiceMark.google: Color(0xFF8F9BFF),
      ServiceMark.antigravity: Color(0xFF8F9BFF),
      ServiceMark.githubcopilot: Color(0xFFB795E8),
      ServiceMark.deepseek: Color(0xFF7590FF),
      ServiceMark.mistral: Color(0xFFF08E45),
      ServiceMark.qwen: Color(0xFFA18CF0),
      ServiceMark.minimax: Color(0xFFEC6C8B),
      ServiceMark.meta: Color(0xFF6D9BFF),
      ServiceMark.nvidia: Color(0xFF92C845),
      ServiceMark.openrouter: Color(0xFF9DB0D6),
      ServiceMark.groq: Color(0xFFF0775A),
      ServiceMark.cerebras: Color(0xFFF0825A),
      ServiceMark.fireworks: Color(0xFFA884F0),
      ServiceMark.together: Color(0xFF6D9BFF),
      ServiceMark.huggingface: Color(0xFFEBC34B),
      ServiceMark.azure: Color(0xFF6F9FF0),
      ServiceMark.bedrock: Color(0xFF4FC2A1),
      ServiceMark.vertexai: Color(0xFF8F9BFF),
      ServiceMark.lmstudio: Color(0xFF9F8CF2),
      ServiceMark.vllm: Color(0xFFEBB94B),
      ServiceMark.cline: Color(0xFFB9A3F0),
      ServiceMark.amp: Color(0xFFF0775A),
    },
  );

  static const light = AxColors(
    brightness: Brightness.light,
    ink1: Color(0xFF0D0E10),
    ink2: Color(0xFF43474D),
    ink3: Color(0xFF53575E),
    ink4: Color(0xFF5F636B),
    onPrimary: Color(0xFFFFFFFF),
    live: Color(0xFF08709C),
    liveText: Color(0xFF06587B),
    attention: Color(0xFF966612),
    attentionText: Color(0xFF6E4A07),
    fault: Color(0xFFBB3D35),
    faultText: Color(0xFF98261F),
    done: Color(0xFF2D7A55),
    doneText: Color(0xFF1B5A3D),
    idle: Color(0xFF6B7078),
    focus: Color(0xFF0874A2),
    selection: Color(0x4D35B9E6),
    hairline: Color(0x120D0E10),
    selected: Color(0x0F0D0E10),
    hover: Color(0x0A0D0E10),
    meterTrack: Color(0x1A0D0E10),
    meterFill: Color(0xFF60646C),
    chassis: SurfaceSpec(Color(0xFFECEDF0)),
    bay: SurfaceSpec(Color(0xFFFBFBFC)),
    canvas: SurfaceSpec(
      Color(0xFFFBFBFC),
      shadows: [Shade(Color(0x140D0E10), 4, 1, .97), Shade(Color(0x0D0D0E10), 18, 4, .97)],
    ),
    plate: SurfaceSpec(
      Color(0xFFFFFFFF),
      border: Color(0x0F0D0E10),
      shadows: [Shade(Color(0x0A0D0E10), 2, 1, .97), Shade(Color(0x0D0D0E10), 16, 4, .97)],
    ),
    block: SurfaceSpec(Color(0xFFF1F2F4)),
    track: SurfaceSpec(Color(0xFFEBECEF)),
    slab: SurfaceSpec(
      Color(0xFFFFFFFF),
      shadows: [Shade(Color(0x1A0D0E10), 3, 1, .97), Shade(Color(0x0A0D0E10), 8, 2, .97)],
    ),
    ghost: SurfaceSpec(Color(0x0A0D0E10)),
    field: SurfaceSpec(Color(0xFFF0F1F3)),
    written: SurfaceSpec(
      Color(0xFFFFFFFF),
      border: Color(0x120D0E10),
      shadows: [Shade(Color(0x0F0D0E10), 4, 1, .97), Shade(Color(0x140D0E10), 20, 5, .97)],
    ),
    key: SurfaceSpec(
      Color(0xFFFFFFFF),
      border: Color(0x170D0E10),
      shadows: [Shade(Color(0x170D0E10), 3, 1, .97)],
    ),
    keyHover: SurfaceSpec(
      Color(0xFFF5F6F7),
      border: Color(0x1F0D0E10),
      shadows: [Shade(Color(0x170D0E10), 3, 1, .97)],
    ),
    keyDown: SurfaceSpec(Color(0xFFE6E7EA)),
    primary: SurfaceSpec(Color(0xFF1B1C1F), shadows: [Shade(Color(0x170D0E10), 3, 1, .97)]),
    primaryHover: SurfaceSpec(Color(0xFF34363B), shadows: [Shade(Color(0x170D0E10), 3, 1, .97)]),
    primaryDown: SurfaceSpec(Color(0xFF0D0E10)),
    overlay: SurfaceSpec(
      Color(0xFFFFFFFF),
      border: Color(0x140D0E10),
      shadows: [Shade(Color(0x240D0E10), 48, 16, .97), Shade(Color(0x140D0E10), 8, 2, .97)],
    ),
    diffAdd: Color(0x222F8A5C),
    diffRemove: Color(0x1FCB453D),
    codePlain: Color(0xFF33363B),
    codeKeyword: Color(0xFF1B57A0),
    codeString: Color(0xFF2F6A2A),
    codeCall: Color(0xFF191A1C),
    codeType: Color(0xFF7B3A94),
    codeNumber: Color(0xFF7F4F08),
    codeComment: Color(0xFF5A5E66),
    codeInline: Color(0xFF2A2C30),
    codeTile: Color(0xFFECEDF0),
    services: {
      ServiceMark.anthropic: Color(0xFFAD4F2B),
      ServiceMark.claude: Color(0xFFAD4F2B),
      ServiceMark.claudecode: Color(0xFFAD4F2B),
      ServiceMark.openai: Color(0xFF0B7559),
      ServiceMark.codex: Color(0xFF0B7559),
      ServiceMark.gemini: Color(0xFF4552C4),
      ServiceMark.google: Color(0xFF4552C4),
      ServiceMark.antigravity: Color(0xFF4552C4),
      ServiceMark.githubcopilot: Color(0xFF6C3FB0),
      ServiceMark.deepseek: Color(0xFF3349C9),
      ServiceMark.mistral: Color(0xFFA9500C),
      ServiceMark.qwen: Color(0xFF5A3FC0),
      ServiceMark.minimax: Color(0xFFB12C50),
      ServiceMark.meta: Color(0xFF2257C4),
      ServiceMark.nvidia: Color(0xFF47700A),
      ServiceMark.openrouter: Color(0xFF4A5D84),
      ServiceMark.groq: Color(0xFFB03E20),
      ServiceMark.cerebras: Color(0xFFB0461A),
      ServiceMark.fireworks: Color(0xFF6238B8),
      ServiceMark.together: Color(0xFF2257C4),
      ServiceMark.huggingface: Color(0xFF85630A),
      ServiceMark.azure: Color(0xFF1F5AA8),
      ServiceMark.bedrock: Color(0xFF0B7559),
      ServiceMark.vertexai: Color(0xFF4552C4),
      ServiceMark.lmstudio: Color(0xFF5640BE),
      ServiceMark.vllm: Color(0xFF85630A),
      ServiceMark.cline: Color(0xFF6C3FB0),
      ServiceMark.amp: Color(0xFFB03E20),
    },
  );
}

/// Text styles. Inter carries words; JetBrains Mono carries code, paths and commands, or the family its
/// person named for them.
class AxType {
  const AxType(this._ink, [this._code = '']);
  final Color _ink;
  final String _code;

  /// The families that are shipped.
  static const words = 'Inter', literals = 'JetBrains Mono';

  TextStyle _w(double size, double weight, double height, {double tracking = 0}) => TextStyle(
    fontFamily: words,
    fontSize: size,
    height: height,
    color: _ink,
    letterSpacing: tracking,
    leadingDistribution: TextLeadingDistribution.even,
    fontVariations: [FontVariation('wght', weight), FontVariation('opsz', size.clamp(14, 32))],
    decoration: TextDecoration.none,
  );

  /// No ligatures: what is shown of a literal is its characters.
  TextStyle _m(double size, double height) => TextStyle(
    fontFamily: _code.isEmpty ? literals : _code,
    // What it has no letters for is shown in the one that is shipped.
    fontFamilyFallback: _code.isEmpty ? null : const [literals],
    fontSize: size,
    height: height,
    color: _ink,
    leadingDistribution: TextLeadingDistribution.even,
    fontVariations: const [FontVariation('wght', 400)],
    fontFeatures: const [FontFeature.disable('liga'), FontFeature.disable('calt')],
    decoration: TextDecoration.none,
  );

  /// Long reading. Measure is capped by the transcript.
  TextStyle get prose => _w(14.5, 400, 1.62, tracking: -.05);
  TextStyle get title => _w(16, 600, 1.35, tracking: -.16);
  TextStyle get heading => _w(22, 600, 1.25, tracking: -.44);
  TextStyle get ui => _w(13.5, 400, 1.4, tracking: -.06);
  TextStyle get uiMedium => _w(13.5, 500, 1.4, tracking: -.06);
  TextStyle get uiStrong => _w(13.5, 600, 1.4, tracking: -.08);
  TextStyle get label => _w(13, 400, 1.4, tracking: -.04);
  TextStyle get labelStrong => _w(13, 500, 1.4, tracking: -.04);
  TextStyle get small => _w(12, 400, 1.4);
  TextStyle get smallStrong => _w(12, 500, 1.4);
  TextStyle get caption => _w(11, 500, 1.2);
  TextStyle get code => _m(12.5, 1.65);
  TextStyle get codeSmall => _m(12, 1.6);
}

abstract final class AxSpace {
  /// The conversation, what is asked in it and where it is written: one column.
  static const double column = 740, gutter = 24;

  /// From an edge to what is in it: words on the canvas [gutter], blocks and keys on it [edge]; words and
  /// blocks on a card [card]; what is in a row or an item of a menu [row], in a chip [chip]. What floats
  /// holds its items [menu] in.
  static const double edge = 16, card = 14, row = 10, chip = 8, menu = 6;

  /// What stands beside that column, in [width].
  static double beside(double width) => math.max(gutter, (width - column) / 2);
}

/// A control, a tile of code, a card or what floats. Corners are continuous, and what is inside is as
/// much less round as it stands in from its holder.
abstract final class AxRadius {
  static const double tick = 5, key = 8, block = 10, card = 12, canvas = 12, written = 16;
}

/// Control sizes. Density changes height and padding, never type size.
enum AxDensity {
  compact(26, 26, 9),
  regular(30, 30, 11),
  roomy(34, 34, 13);

  const AxDensity(this.control, this.row, this.pad);
  final double control, row, pad;
}

/// Springs. A control answers in under 120 ms; nothing waits for an animation to end.
abstract final class AxMotion {
  /// Presses, hovers, switches: critically damped.
  static final SpringDescription snap = SpringDescription.withDampingRatio(
    mass: 1,
    stiffness: 1400,
    ratio: 1,
  );

  /// What slides to another place: a thumb in its trough. Enough to be felt, too little to bounce.
  static final SpringDescription slide = SpringDescription.withDampingRatio(
    mass: 1,
    stiffness: 620,
    ratio: .84,
  );

  /// Panels, selections, strips: a trace of overshoot.
  static final SpringDescription glide = SpringDescription.withDampingRatio(
    mass: 1,
    stiffness: 520,
    ratio: .86,
  );

  /// How long a ground takes to come under the hand.
  static const Duration fade = Duration(milliseconds: 110);
  static const Duration hoverDelay = Duration(milliseconds: 450);

  /// How long something new under a resting pointer cannot be pressed: a double click.
  static const Duration settle = Duration(milliseconds: 500);

  /// How long what was gone to is marked.
  static const Duration pointed = Duration(seconds: 1);
  static const Duration turn = Duration(milliseconds: 1400);
  static const Duration blink = Duration(milliseconds: 1060);
}

@immutable
class AxTheme {
  const AxTheme({this.colors = AxColors.dark, this.density = AxDensity.regular, this.code = ''});
  final AxColors colors;
  final AxDensity density;

  /// The family of literals; empty: the one that is shipped.
  final String code;
  AxType get type => AxType(colors.ink1, code);
  @override
  bool operator ==(Object other) =>
      other is AxTheme && other.colors == colors && other.density == density && other.code == code;
  @override
  int get hashCode => Object.hash(colors, density, code);
}

class Ax extends InheritedWidget {
  const Ax({required this.theme, required super.child, super.key});
  final AxTheme theme;
  static AxTheme of(BuildContext c) =>
      c.dependOnInheritedWidgetOfExactType<Ax>()?.theme ?? const AxTheme();
  @override
  bool updateShouldNotify(Ax old) => old.theme != theme;
}

extension AxText on TextStyle {
  TextStyle ink(Color c) => copyWith(color: c);
}

/// The sixteen colours a terminal program names by number, for a dark and a light ground. Programs
/// expect red to be red; these are toned to sit on the canvas.
const _ansiDark = [
  Color(0xFF2A2C31),
  Color(0xFFE5767B),
  Color(0xFF8BC48A),
  Color(0xFFE2C16E),
  Color(0xFF7AA7E8),
  Color(0xFFC797E3),
  Color(0xFF6FC3CF),
  Color(0xFFC9CCD3),
  Color(0xFF6B6F78),
  Color(0xFFF08F93),
  Color(0xFFA3D9A1),
  Color(0xFFF0D48A),
  Color(0xFF9BC0F2),
  Color(0xFFD8B0EF),
  Color(0xFF8FD6E0),
  Color(0xFFF2F3F5),
];
const _ansiLight = [
  Color(0xFF1F2126),
  Color(0xFFC2363C),
  Color(0xFF2F7D33),
  Color(0xFF8A6A0E),
  Color(0xFF2B5FB8),
  Color(0xFF8A3FB0),
  Color(0xFF167C8A),
  Color(0xFF5A5E66),
  Color(0xFF6B6F78),
  Color(0xFFD9474D),
  Color(0xFF3B8F3F),
  Color(0xFFA07B12),
  Color(0xFF3A70CC),
  Color(0xFF9B4EC2),
  Color(0xFF1E8FA0),
  Color(0xFF2A2C31),
];

/// A colour a terminal program asked for: `0`..`255` (the sixteen above, a cube of 216 and 24 greys,
/// as terminals have them) or `#rrggbb`. Null: the ground's own.
Color? terminalColor(String? spec, AxColors c) {
  if (spec == null) return null;
  if (spec.startsWith('#') && spec.length == 7) {
    final v = int.tryParse(spec.substring(1), radix: 16);
    return v == null ? null : Color(0xFF000000 | v);
  }
  final i = int.tryParse(spec);
  if (i == null || i < 0 || i > 255) return null;
  final dark = c.canvas.fill.computeLuminance() < .5;
  if (i < 16) return (dark ? _ansiDark : _ansiLight)[i];
  if (i >= 232) {
    final g = 8 + (i - 232) * 10;
    return Color.fromARGB(255, g, g, g);
  }
  final n = i - 16;
  int part(int v) => v == 0 ? 0 : 55 + v * 40;
  return Color.fromARGB(255, part(n ~/ 36), part(n ~/ 6 % 6), part(n % 6));
}
