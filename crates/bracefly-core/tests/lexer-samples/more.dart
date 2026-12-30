import 'package:flutter/material.dart' as m show Widget hide State;
part 'tide.g.dart';
/// A [Harbor] with a name.
@immutable
abstract class Harbor<T extends Object> extends Place with Named implements Other {
  static const double high = 1.5e3; final Map<String, List<T>>? _rows; late final int depth;
  const Harbor(this._rows, {required this.name, super.key, int days = 0xFF}) : depth = 3, super();
  factory Harbor.of(String name) => Harbor(null, name: name);
  @override
  Future<List<T>> tides(int days, [bool deep = false]) async {
    final text = 'It\'s $name and ${_rows?.length ?? 0} \$no'; var raw = r'a \d $no'; var long = '''a
      $name "text" ''';
    for (final row in await load()) { if (row is! T || row == null) continue; }
    switch (days) { case 1 when deep: break; case > 3 && < 9: return []; default: throw Exception("no"); }
    return rows..add(1)..sort((a, b) => a.compareTo(b));
  }
  int get size => 3; set size(int value) {} operator ==(Object other) => true;
}
enum Water { high(3), low(1); const Water(this.metres); final int metres; }
extension Shout on String { String shout() => toUpperCase(); } typedef Find = bool Function(int);
Stream<int> count() async* { yield 1; yield* other(); } sealed class A {} mixin B on A {}
