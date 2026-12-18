<?php

namespace Harbor\Deck;

use Harbor\Anchor\{Anchor, Chain as Line};  // => import anchor-kit:src/Anchor.php::Anchor; import anchor-kit:src/Chain.php::Chain
use Harbor\Anchor\Gear;
use function Harbor\Anchor\weigh;  // => import anchor-kit:src/functions.php::weigh

class Deck
{
    /** @var Anchor[] */
    private array $anchors = [];  // => ref anchor-kit:src/Anchor.php::Anchor

    public function rig(): void
    {
        $anchor = Anchor::drop('stern');  // => call anchor-kit:src/Anchor.php::Anchor.drop
        $this->anchors[] = $anchor;  // => field ::Deck.$anchors
        weigh($anchor)->shackle()->pin();  // => call anchor-kit:src/functions.php::weigh; call anchor-kit:src/Anchor.php::Anchor.shackle; call anchor-kit:src/Gear/Shackle.php::Shackle.pin
        $shackle = new Gear\Shackle();  // => call anchor-kit:src/Gear/Shackle.php::Shackle
        $spare = new \Harbor\Anchor\Gear\Shackle();  // => call anchor-kit:src/Gear/Shackle.php::Shackle
        foreach ($this->anchors as $one) {  // => field ::Deck.$anchors
            $one->wind();  // => call anchor-kit:src/Capstan.php::Capstan.wind
        }
        $hold = fn(Anchor $a) => $a->haul(2);  // => ref anchor-kit:src/Anchor.php::Anchor; call anchor-kit:src/Capstan.php::Capstan.haul
        /** @var Line $line */  // => ref anchor-kit:src/Chain.php::Chain
        $line = $this->find('bow');  // => call ::Deck.find
        $line->haul(3);  // => call anchor-kit:src/Chain.php::Chain.haul
        if ($line instanceof Anchor && $line->shackle()->pin()) {  // => ref anchor-kit:src/Anchor.php::Anchor; call anchor-kit:src/Anchor.php::Anchor.shackle; call anchor-kit:src/Gear/Shackle.php::Shackle.pin
            $line->wind();  // => call anchor-kit:src/Capstan.php::Capstan.wind
        }
        $tow = new class($shackle) extends Anchor {  // => call ::Deck.rig.Anchor$31; call anchor-kit:src/Anchor.php::Anchor.constructor; inherits anchor-kit:src/Anchor.php::Anchor; ref ::Deck.rig.Anchor$31
        };
        $tow->wind();  // => call anchor-kit:src/Capstan.php::Capstan.wind
        $weigh = 1;
        weigh($tow);  // => call anchor-kit:src/functions.php::weigh
        throw new \InvalidArgumentException('none');
    }

    /** @return Line|null */
    private function find(string $name)  // => ref anchor-kit:src/Chain.php::Chain
    {
        return \Harbor\Anchor\Depth::Deep->fathoms() > 1 ? null : Anchor::drop($name);  // => ref anchor-kit:src/Depth.php::Depth; call anchor-kit:src/Depth.php::Depth.fathoms; call anchor-kit:src/Anchor.php::Anchor.drop; field anchor-kit:src/Depth.php::Depth.Deep
    }
}
