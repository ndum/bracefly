const limit = 3;
typedef Rows = List<Tide>;

abstract class Harbor<T> extends Place with Named implements Other {
  final String name;
  static int count = 0;
  final Map<String, List<T>> _rows = {};
  late Tide first;
  Harbor(this.name, {required int days, String? pier});
  Harbor.of(String name) : this.name = name;
  factory Harbor.none() => Harbor('');
  int get depth => 3;
  Future<List<Tide>> tides(int days, [bool deep = false]) async {
    var local = 3;
    return [];
  }
}

enum Water { high, low }
extension Shout on String { String shout() => this; }
void main(List<String> arguments) {}
