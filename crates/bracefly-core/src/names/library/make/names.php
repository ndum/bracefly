<?php
// Prints the list of PHP from the names in php.txt, as make.py asks for it.
function taken(ReflectionFunctionAbstract $own): string
{
    $shown = [];
    foreach ($own->getParameters() as $one) {
        $type = $one->hasType() ? $one->getType() . ' ' : '';
        $value = $one->isOptional() && !$one->isVariadic() && $one->isDefaultValueAvailable() ? ' = ' . preg_replace('/\s+/', '', var_export($one->getDefaultValue(), true)) : '';
        $shown[] = $type . ($one->isPassedByReference() ? '&' : '') . ($one->isVariadic() ? '...' : '') . '$' . $one->getName() . $value;
    }
    return '(' . implode(', ', $shown) . ')';
}
function given(ReflectionFunctionAbstract $own): string
{
    $type = $own->hasReturnType() ? $own->getReturnType() : ($own->hasTentativeReturnType() ? $own->getTentativeReturnType() : '');
    return $type == 'void' || $type == '' ? '' : ' ' . preg_replace('/\|false$/', '', (string) $type);
}
foreach (file($argv[1], FILE_IGNORE_NEW_LINES) as $line) {
    if ($line === '' || $line[0] === '#') continue;
    // What an extension has that is not loaded here stands there as it is.
    if ($line[0] === '=') { echo substr($line, 2), "\n"; continue; }
    $words = explode(' ', $line);
    if ($words[0] === 'class') {
        $own = new ReflectionClass($words[1]);
        $above = $own->getParentClass();
        echo "type {$words[1]}" . ($above ? ": {$above->getName()}" : '') . "\n";
        foreach (array_slice($words, 2) as $name) {
            if (!$own->hasMethod($name)) { fwrite(STDERR, "PHP has no {$words[1]}::$name\n"); continue; }
            $one = $own->getMethod($name);
            echo '  ' . ($one->isStatic() ? 'static ' : '') . $name . taken($one) . given($one) . "\n";
        }
        continue;
    }
    foreach ($words as $name) {
        // Words of the language that look like functions.
        if (in_array($name, ['isset', 'empty'])) { echo "$name(\$value) bool\n"; continue; }
        if (!function_exists($name)) { fwrite(STDERR, "PHP has no $name\n"); continue; }
        $one = new ReflectionFunction($name);
        echo $name . taken($one) . given($one) . "\n";
    }
}
