// A made-up file.
#nullable enable
using System.Collections.Generic;
using static System.Math;

namespace Shop.App;

/// <summary>A point.</summary>
public record Point(int X, int Y);

[Serializable, Obsolete("use \"Other\"")]
public sealed partial class Store<T> : IStore where T : class, new()
{
    private const int MaxSize = 1_000;
    public string? Name { get; private set; } = "shop";
    public int Count => items.Count;
    private readonly Dictionary<string, T> items = [];

    public Store(int size) => this.size = size;

    [HttpGet("items/{id}")]
    public async Task<T?> FindAsync(string key, [FromBody] Item item)
    {
        if (key is null) throw new ArgumentNullException(nameof(key));
        await Task.Delay(100m);
        var path = @"C:\new\""folder""";
        var text = $"{key,10}: {item.Price:N2} {{x}} {(a ? "b" : "c")}\n";
        var both = $@"{path}\{key}";
        var raw = """
            { "a": "b" }
            """;
        var json = $$"""{ "a": {{Name}} }""";
        lock (items)
        {
            items[key] = item?.Value ?? default;
        }
        var names = from x in items
                    where x.Key.Length > 2
                    orderby x.Key descending
                    select x.Value;
        return names switch
        {
            { Length: > 1 } => 'x',
            _ => MAX_VALUE,
        };
    }

    #region Helpers
    static int Add(int a, int b) => a + b;
    #endregion
}
