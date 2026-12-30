// Prints the list of Java from the names in java.txt, as make.py asks for it.
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;

class Names {
    static String shown(Type type) {
        String text = type.getTypeName().replaceAll("[a-z][\\w]*\\.", "").replace('$', '.');
        text = text.replaceAll("\\? (super|extends) ", "").replaceAll("<\\?(, \\?)*>", "").replace("Map.Entry", "Entry");
        return text.equals("void") ? "" : text;
    }

    static String of(Member own) {
        return Modifier.isStatic(own.getModifiers()) ? "static " : "";
    }

    static String taken(Executable own) {
        var types = Arrays.stream(own.getGenericParameterTypes()).map(Names::shown).toList();
        var text = new ArrayList<>(types);
        if (own.isVarArgs() && !text.isEmpty()) text.set(text.size() - 1, text.getLast().replaceAll("\\[\\]$", "…"));
        return "(" + String.join(", ", text) + ")";
    }

    /// What is done with nothing is seldom meant, and a text more often than a number.
    static int rank(Method own) {
        var types = Arrays.asList(own.getParameterTypes());
        boolean isText = types.contains(String.class) || types.contains(Object.class) || types.contains(CharSequence.class);
        return own.getReturnType() == void.class ? (isText ? 0 : types.isEmpty() ? 2 : 1) : (isText || types.isEmpty() ? 0 : 1);
    }

    public static void main(String[] arguments) throws Exception {
        for (String line : Files.readAllLines(Path.of(arguments[0]))) {
            if (line.startsWith("#") || line.isBlank()) continue;
            String[] words = line.split(" ");
            Class<?> own = Class.forName(words[0].contains(".") ? words[0] : "java.lang." + words[0]);
            String types = Arrays.stream(own.getTypeParameters()).map(TypeVariable::getName).collect(Collectors.joining(", "));
            var bases = new ArrayList<Type>();
            if (own.getGenericSuperclass() != null && own.getSuperclass() != Object.class) bases.add(own.getGenericSuperclass());
            for (Type base : own.getGenericInterfaces()) if (!base.getTypeName().matches(".*(Serializable|Constable|ConstantDesc|Cloneable|RandomAccess|CharSequence|TemporalAdjuster).*")) bases.add(base);
            System.out.println("type " + own.getSimpleName() + (types.isEmpty() ? "" : "<" + types + ">")
                + (bases.isEmpty() ? "" : ": " + bases.stream().map(Names::shown).collect(Collectors.joining(", "))));
            for (String name : Arrays.copyOfRange(words, 1, words.length)) {
                var all = Arrays.stream(own.getMethods()).filter(one -> one.getName().equals(name) && !one.isAnnotationPresent(Deprecated.class)).toList();
                var plain = all.stream().filter(one -> !one.isBridge()).toList();
                var functions = (plain.isEmpty() ? all : plain).stream()
                    .sorted(Comparator.comparingInt(Names::rank).thenComparingInt(Method::getParameterCount).thenComparing(Names::taken)).limit(3).toList();
                for (var one : functions) System.out.println(("  " + of(one) + name + taken(one) + " " + shown(one.getGenericReturnType())).stripTrailing());
                var field = Arrays.stream(own.getFields()).filter(one -> one.getName().equals(name)).findFirst();
                field.ifPresent(one -> System.out.println("  " + of(one) + name + " " + shown(one.getGenericType())));
                if (functions.isEmpty() && field.isEmpty()) System.err.println("Java has no " + own.getName() + "." + name);
            }
        }
    }
}
