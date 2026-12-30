package com.example.app;

import static java.util.List.of;
import java.util.Map;

/**
 * A made-up class.
 */
@Service("shop")
public final class Shop<T extends Item> extends Base implements Closeable {
    private static final int MAX_SIZE = 1_000;
    private final Map<String, List<T>> items = new HashMap<>();
    protected double rate = 0.5f, other = 1e-3;

    public Shop(int size) {
        super(size);
        this.size = size;
    }

    @Override
    public synchronized void close() throws IOException {
        if (closed || items.isEmpty()) {
            return;
        }
        for (var entry : items.entrySet()) {
            System.out.println("a\t" + entry.getKey() + 'x' + '\u0041');
        }
        flush();
    }

    static <K, V> Map<K, V> copy(Map<K, V> map) {
        return new HashMap<>(map);
    }

    abstract int size();

    record Point(int x, int y) {
        Point {
            assert x >= 0 : "negative";
        }
    }

    sealed interface Shape permits Circle, Square {}

    String text(Object value) {
        String block = """
            {"key": "a\nb"}
            """;
        return switch (value) {
            case Integer i when i > MAX_SIZE -> "large";
            case Color.RED -> Shop.NAME;
            default -> { yield value.toString(); }
        };
    }
}
