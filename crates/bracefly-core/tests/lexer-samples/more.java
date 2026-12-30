@Entity(name = "harbor") @SuppressWarnings({"unchecked"}) @Deprecated
public @interface Mark { String value() default ""; }

package ch.tide.harbor;
import static java.util.stream.Collectors.*;
/** A harbor. @param <T> the type {@code of} it */
@Entity(name = "harbor") @SuppressWarnings({"unchecked", "raw"})
public sealed abstract class Harbor<T extends Comparable<? super T>> extends Place implements Named permits Pier {
    private static final long LIMIT = 0xFFL, OTHER = 1_000_000L; volatile char letter = '\u0041', quote = '\'';
    protected final Map<String, List<T>> rows = new HashMap<>();
    public Harbor(String name, int... days) { super(name); this.name = name; }
    @Override
    public <K> Optional<K> tides(final int days, Function<T, K> find) throws IOException, Error {
        var text = """
            A block "of" text \t
            ends.""";
        for (T row : rows.get("a")) if (row instanceof Tide tide && tide.height() > 3.5f) continue;
        int kind = switch (days) { case 1, 2 -> 3; case 7 -> { yield 4; } default -> throw new Error("no"); };
        do { days--; } while (days > 0 ? true : false);
        synchronized (this) { rows.values().stream().map(String::valueOf).filter(own -> !own.isEmpty()).toList(); }
        return null;
    }
    enum Water { HIGH("a") { }, LOW; }
    record Point(int x, int y) { Point { assert x > 0; } }
    @interface Mark { String value() default ""; }
}
