<?php
namespace Tides;

const LIMIT = 3;

abstract class Harbor extends Place implements Named
{
    public const SIGN = 'a';
    private ?array $rows = [];
    protected static int $count = 0;
    public function __construct(private readonly string $name, int $days = 3) {}
    public static function of(string $name): ?static { return null; }
    abstract protected function tides(int $days, array ...$more): array;
}

enum Water: string { case High = 'h'; case Low = 'l'; }
function draw(array &$rows, $color = 'navy') { $local = 3; }
