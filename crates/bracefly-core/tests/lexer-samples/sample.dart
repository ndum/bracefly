import 'package:flutter/material.dart' show Widget;
part of 'shop.dart';

/// A made-up widget.
@immutable
class ShopPage extends StatefulWidget with Mixin implements Shown {
  const ShopPage({super.key, required this.title, this.size = 10});

  final String title;
  static const int maxSize = 0xFF;
  late final Map<String, int> _items;

  factory ShopPage.fromJson(Map<String, dynamic> json) => ShopPage(title: json['title']);

  int get total => _items.length;
  set total(int value) {}

  @override
  Widget build(BuildContext context) {
    final names = items.map((item) => item.name).toList();
    return Text('Hi $title, ${names.join(", ")}\n', style: null);
  }

  Future<void> load() async {
    await for (final item in stream) {
      yield item;
    }
    var raw = r'C:\new' "a\u{41}";
    var long = '''
      ${raw.length} $raw
    ''';
    items
      ..add(1)
      ..sort();
    if (x is! String && y != null) throw StateError('no');
  }
}

/* A block /* that nests. */ */
sealed class Shape {}
enum Color { red, green }
typedef Handler = void Function(int);
void main() => runApp(const ShopPage(title: 'a'));
