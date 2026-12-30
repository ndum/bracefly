package tide;

@Component("a, b")
public abstract class Harbor<T extends Tide> extends Place implements Named, Closeable {
    private static final int LIMIT = 3;
    protected Map<String, List<Tide>> rows = new HashMap<>(), others;
    private int[] hours;
    public Harbor(String name, int... days) { super(name); }
    @Override
    public <K> List<K> tides(final Map<String, K> of, int days)
        throws IOException {
        int local = 3;
        return null;
    }
    interface Named { String name(); default void show() {} }
    enum Water { HIGH("a"), LOW("b"); private final String sign; Water(String sign) { this.sign = sign; } }
    record Point(int x, int y) {}
}
