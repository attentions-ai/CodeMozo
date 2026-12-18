<?php

namespace Harbor\Anchor;

use Harbor\Anchor\Gear\Shackle;  // => import src/Gear/Shackle.php::Shackle

class Anchor implements Chain  // => inherits src/Chain.php::Chain
{
    use Capstan;  // => inherits src/Capstan.php::Capstan

    public function __construct(private Shackle $shackle, protected string $name = 'bow')  // => ref src/Gear/Shackle.php::Shackle
    {
    }

    public static function drop(string $name): static  // => ref ::Anchor
    {
        return new static(new Shackle(), $name);  // => call ::Anchor; call ::Anchor.constructor; call src/Gear/Shackle.php::Shackle
    }

    public function shackle(): Shackle  // => ref src/Gear/Shackle.php::Shackle
    {
        return $this->shackle;  // => field ::Anchor.$shackle
    }

    public function trim(string $text): string
    {
        return trim($text);
    }
}
