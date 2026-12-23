<?php
// run.php /corpus /out: runs PHPStan with the judge's rule and writes defs.tsv, refs.tsv and bases.tsv.
[$_, $corpus, $out] = $argv;
$cmd = "/judge/vendor/bin/phpstan analyse -c /judge/judge.neon -a /judge/Judge.php --error-format=json --no-progress --memory-limit=8G 2>/dev/null";
$json = json_decode(shell_exec($cmd), true);
$files = ['DEF' => [], 'REF' => [], 'BASE' => []];
$other = 0;
foreach ($json['files'] ?? [] as $file => $result) {
    foreach ($result['messages'] as $m) {
        if (($m['identifier'] ?? '') !== 'codemozo.fact') { $other++; continue; }
        [$what, $row] = explode("\t", $m['message'], 2);
        $files[$what][$row] = true;
    }
}
file_put_contents("$out/defs.tsv", implode("\n", array_keys($files['DEF'])) . "\n");
file_put_contents("$out/refs.tsv", implode("\n", array_keys($files['REF'])) . "\n");
file_put_contents("$out/bases.tsv", implode("\n", array_keys($files['BASE'])) . "\n");
$count = [];
foreach (array_keys($files['REF']) as $r) {
    $p = explode("\t", $r);
    $k = $p[4] . ' ' . ($p[6] === '' ? 'unknown' : ($p[6] === 'outside' ? 'outside' : 'code'));
    $count[$k] = ($count[$k] ?? 0) + 1;
}
ksort($count);
echo count($files['DEF']), " defs, ", count($files['REF']), " refs, ", count($files['BASE']), " bases, ", $other, " other messages\n";
echo json_encode($count), "\n";
foreach (array_slice($json['errors'] ?? [], 0, 5) as $e) { echo "error: ", substr($e, 0, 300), "\n"; }
