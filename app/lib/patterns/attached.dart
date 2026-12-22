import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import '../host/proto.dart';
import '../transcript/safe_text.dart';
import '../ui/icons.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';

/// How much that is, for a person.
String bytesOf(int n) => n < 1000
    ? '$n B'
    : n < 1000000
    ? '${(n / 1000).round()} kB'
    : '${(n / 1000000).toStringAsFixed(1)} MB';

/// A picture by its name, read when it is drawn. Only the first of several that move. Decoded off
/// the UI isolate, and no larger than it is shown ([small]).
class Picture extends ImageProvider<Picture> {
  const Picture(this.id, this.read);
  final String id;
  final Future<Uint8List> Function() read;

  static ImageProvider small(
    String id,
    Future<Uint8List> Function() read,
    double high,
    double dpr,
  ) => ResizeImage(
    Picture(id, read),
    // Twice as wide as high at most, or it would be drawn from too little.
    width: (high * 2 * dpr).ceil(),
    height: (high * 2 * dpr).ceil(),
    policy: ResizeImagePolicy.fit,
  );

  @override
  Future<Picture> obtainKey(ImageConfiguration configuration) => SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(Picture key, ImageDecoderCallback decode) =>
      OneFrameImageStreamCompleter(_first(decode));

  Future<ImageInfo> _first(ImageDecoderCallback decode) async {
    final codec = await decode(await ui.ImmutableBuffer.fromUint8List(await read()));
    try {
      return ImageInfo(image: (await codec.getNextFrame()).image);
    } finally {
      codec.dispose();
    }
  }

  @override
  bool operator ==(Object other) => other is Picture && other.id == id;
  @override
  int get hashCode => id.hashCode;
}

/// Where the bytes of what was attached are had, for whoever shows it below.
class AttachedScope extends InheritedWidget {
  const AttachedScope({required this.read, required super.child, super.key});
  final Future<Uint8List> Function(String id) read;
  static AttachedScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AttachedScope>();
  @override
  bool updateShouldNotify(AttachedScope old) => false;
}

/// What it is, in a word or two.
String kindOf(Attached a) => switch (a) {
  Attached(kind: AttachedKind.image, :final width?, :final height?) => '$width × $height',
  _ => bytesOf(a.bytes),
};

/// A picture as it is, on its corners; while it is read, and if it cannot be, room of its size.
class AttachedPicture extends StatelessWidget {
  const AttachedPicture(
    this.image,
    this.of, {
    required this.high,
    required this.wide,
    super.key,
    this.radius = AxRadius.key,
  });

  final double radius;
  final ImageProvider image;
  final Attached of;
  final double high, wide;
  @override
  Widget build(BuildContext context) {
    final c = Ax.of(context).colors;
    final (w, h) = ((of.width ?? 1).toDouble(), (of.height ?? 1).toDouble());
    // Never larger than it is, nor so small that it cannot be found.
    final fit = [wide / w, high / h, 1.0].reduce((a, b) => a < b ? a : b);
    final size = Size((w * fit).clamp(24, wide), (h * fit).clamp(24, high));
    return Semantics(
      image: true,
      label: '${oneLine(literal(of.name), 80)}, a picture',
      child: ExcludeSemantics(
        child: ClipRRect(
          borderRadius: BorderRadius.circular(radius),
          child: ColoredBox(
            color: c.track.fill,
            child: SizedBox.fromSize(
              size: size,
              child: Image(
                image: image,
                fit: BoxFit.cover,
                gaplessPlayback: true,
                errorBuilder: (_, _, _) => const Center(child: AxGlyph(AxIcon.file)),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// What went with a message: pictures, and the names of the rest.
class AttachedList extends StatelessWidget {
  const AttachedList(this.all, {super.key});
  final List<Attached> all;
  static const _high = 180.0, _wide = 320.0;
  @override
  Widget build(BuildContext context) {
    final read = AttachedScope.maybeOf(context)?.read;
    final dpr = MediaQuery.devicePixelRatioOf(context);
    return Wrap(
      spacing: 6,
      runSpacing: 6,
      crossAxisAlignment: WrapCrossAlignment.end,
      children: [
        for (final a in all)
          if (a.kind == AttachedKind.image && a.width != null && read != null)
            AttachedPicture(
              Picture.small(a.id, () => read(a.id), _high, dpr),
              a,
              high: _high,
              wide: _wide,
            )
          else
            AttachedChip(name: a.name, detail: kindOf(a)),
      ],
    );
  }
}

/// One thing that is attached, by its name. Where it can be taken away again, with the keys for it.
class AttachedChip extends StatelessWidget {
  const AttachedChip({
    required this.name,
    required this.detail,
    super.key,
    this.picture,
    this.fault = false,
    this.keys = const [],
    this.icon = AxIcon.file,
  });
  final String name, detail;
  final Widget? picture;
  final AxIcon icon;

  /// [detail] says what went wrong.
  final bool fault;
  final List<Widget> keys;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: Surface(
        c.ghost,
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: t.density.control, maxWidth: fault ? 620 : 360),
          child: Padding(
            padding: EdgeInsets.only(
              left: picture == null ? AxSpace.chip : 3,
              right: keys.isEmpty ? AxSpace.chip : 2,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                picture ?? AxGlyph(fault ? AxIcon.warn : icon, color: fault ? c.faultText : c.ink3),
                const SizedBox(width: 7),
                Flexible(
                  child: Text(
                    oneLine(literal(name), 120),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.label.ink(c.ink1),
                  ),
                ),
                const SizedBox(width: 7),
                Flexible(
                  flex: fault ? 3 : 1,
                  child: Text(
                    detail,
                    // Why it is not there is read to its end.
                    maxLines: fault ? 4 : 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.label.ink(fault ? c.faultText : c.ink3),
                  ),
                ),
                if (keys.isNotEmpty) const SizedBox(width: 4),
                ...keys,
              ],
            ),
          ),
        ),
      ),
    );
  }
}
