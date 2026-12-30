<!DOCTYPE html>
<html lang="<?= $lang ?>">
<head>
<style>
p { color: <?= $color ?>; }
</style>
<?php
/**
 * A made-up page.
 */
declare(strict_types=1);

namespace App\Shop;

use App\Models\{User, Item};

#[Route('/shop')]
final class Page extends Base implements Shown
{
    const MAX_SIZE = 1_000;
    private ?string $name = null;

    public function __construct(private readonly int $size = 10)
    {
        parent::__construct($size); // done ?>
<p>text</p>
<?php
    }

    public static function find(string $key): ?self
    {
        $path = 'it\'s \n' . "a\t{$this->items[$key]} $name ${key}\n";
        $sql = <<<SQL
            SELECT * FROM {$table} WHERE id = $id
            SQL;
        $raw = <<<'EOT'
no $code here
EOT;
        foreach ($items as $index => $item) {
            echo $item->name, $item->price(2.5), self::MAX_SIZE;
        }
        # A comment.
        return $value ?? fn($x) => $x?->next instanceof static;
    }
}
?>
</head>
<body>
<?php if ($user): ?>
  <p class="<?php echo $class; ?>" onclick="go(1)">Hello <?= htmlspecialchars($user->name) ?>!</p>
<?php endif ?>
</body>
</html>
