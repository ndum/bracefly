// Prints the list of C# from the names in csharp.txt, as make.py asks for it.
#:property PublishAot=false
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;

var words = new Dictionary<string, string> {
    ["Int32"] = "int", ["Int64"] = "long", ["String"] = "string", ["Boolean"] = "bool", ["Double"] = "double", ["Single"] = "float", ["Object"] = "object",
    ["Char"] = "char", ["Byte"] = "byte", ["Decimal"] = "decimal", ["UInt32"] = "uint", ["UInt64"] = "ulong", ["Void"] = "", ["Int16"] = "short",
};
string Shown(Type type) {
    if (type.IsByRef) return Shown(type.GetElementType()!);
    if (type.IsArray) return Shown(type.GetElementType()!) + "[]";
    if (Nullable.GetUnderlyingType(type) is { } inner) return Shown(inner) + "?";
    var name = Regex.Replace(type.Name, "`.*", "");
    if (type.IsGenericType) return name + "<" + string.Join(", ", type.GetGenericArguments().Select(Shown)) + ">";
    return words.GetValueOrDefault(name, name);
}
string Taken(MethodBase own, int skip) => "(" + string.Join(", ", own.GetParameters().Skip(skip).Select(one =>
    (one.IsOut ? "out " : one.ParameterType.IsByRef ? "ref " : one.IsDefined(typeof(ParamArrayAttribute)) ? "params " : "") + Shown(one.ParameterType) + " " + one.Name)) + ")";
// What is done with nothing is seldom meant, and a text more often than a number.
int Rank(MethodInfo own) {
    var types = own.GetParameters().Select(one => one.ParameterType).ToList();
    var isText = types.Contains(typeof(string)) || types.Contains(typeof(object));
    return own.ReturnType == typeof(void) ? (isText ? 0 : types.Count == 0 ? 2 : 1) : (isText || types.Count == 0 ? 0 : 1);
}
var everything = AppDomain.CurrentDomain.GetAssemblies().ToList();
foreach (var name in new[] { "System.Console", "System.Collections", "System.Collections.Concurrent", "System.Linq", "System.Net.Http", "System.Net.Primitives", "System.Text.Json", "System.Text.RegularExpressions", "System.Threading", "System.Threading.Tasks.Parallel", "System.Diagnostics.Process", "System.Private.Uri", "System.Runtime", "System.Text.Encoding.Extensions" })
    try { everything.Add(Assembly.Load(name)); } catch { }
foreach (var line in File.ReadLines(args[0])) {
    if (line.StartsWith('#') || line.Length == 0) continue;
    var asked = line.Split(' ');
    var own = everything.Select(one => one.GetType(asked[0])).FirstOrDefault(one => one != null);
    if (own == null) { Console.Error.WriteLine("C# has no " + asked[0]); continue; }
    var types = own.IsGenericTypeDefinition ? "<" + string.Join(", ", own.GetGenericArguments().Select(one => one.Name)) + ">" : "";
    var isLinq = own.Name == "Enumerable";
    var bases = new List<string>();
    if (own.BaseType is { } above && above != typeof(object) && above != typeof(ValueType) && above != typeof(Enum) && above.Name != "MarshalByRefObject") bases.Add(Shown(above));
    foreach (var one in own.GetInterfaces()) if (one.Name is "IEnumerable`1" or "IList`1" or "IDictionary`2" or "ICollection`1") bases.Add(Shown(one));
    var simple = Regex.Replace(own.Name, "`.*", "");
    simple = words.GetValueOrDefault(simple, simple);
    Console.WriteLine("type " + simple + types + (bases.Count == 0 || isLinq ? "" : ": " + string.Join(", ", bases.Distinct())));
    var later = new List<string>();
    foreach (var name in asked.Skip(1)) {
        const BindingFlags Any = BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static | BindingFlags.FlattenHierarchy;
        var functions = own.GetMethods(Any).Where(one => one.Name == name && !one.IsDefined(typeof(ObsoleteAttribute)) && !one.GetParameters().Any(p => p.ParameterType.IsByRefLike || p.ParameterType.IsPointer))
            .OrderBy(Rank).ThenBy(one => one.GetParameters().Length).ThenBy(one => Taken(one, 0)).ToList();
        // What belongs to what it takes first.
        foreach (var one in functions.Where(one => !one.IsDefined(typeof(ExtensionAttribute), false)).Take(3)) Console.WriteLine(("  " + (one.IsStatic ? "static " : "") + name + Taken(one, 0) + " " + Shown(one.ReturnType)).TrimEnd());
        foreach (var one in functions.Where(one => one.IsDefined(typeof(ExtensionAttribute), false)).Take(2)) later.Add(("  " + name + Taken(one, 1) + " " + Shown(one.ReturnType)).TrimEnd().Replace("TSource", "T").Replace("TResult", "R"));
        var value = own.GetProperties(Any).Where(one => one.Name == name).Select(one => (one.PropertyType, one.GetMethod!.IsStatic))
            .Concat(own.GetFields(Any).Where(one => one.Name == name).Select(one => (one.FieldType, one.IsStatic))).FirstOrDefault();
        if (value.Item1 != null) Console.WriteLine("  " + (value.Item2 ? "static " : "") + name + " " + Shown(value.Item1));
        else if (functions.Count == 0) Console.Error.WriteLine("C# has no " + own.FullName + "." + name);
    }
    if (later.Count > 0) { Console.WriteLine("type IEnumerable<T>"); foreach (var one in later) Console.WriteLine(one); }
}
