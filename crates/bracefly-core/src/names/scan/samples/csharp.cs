namespace Tides;

public static class Shout
{
    public static string Loud(this string own, int times = 1) => own;
}

public sealed partial class Harbor : Place, INamed
{
    public const int Limit = 3;
    private readonly Dictionary<string, List<Tide>> _rows = new();
    public string? Name { get; init; }
    public event EventHandler? Changed;
    internal static Harbor Of<T>(T own) where T : class { return new(); }
    public async Task<IReadOnlyList<Tide>> LoadAsync(
        string name,
        CancellationToken token = default)
    {
        var local = 3;
        return [];
    }
}

public enum Water { High, Low }
public record struct Point(int X, int Y);
public interface INamed { string Name { get; } void Show(); }
