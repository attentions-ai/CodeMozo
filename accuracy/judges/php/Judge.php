<?php
// What PHPStan knows about every definition and every use. Each fact is reported as an error
// with the identifier codemozo.fact, whose message is one tab-separated row.
namespace CodeMozoJudge;

use PhpParser\Node;
use PhpParser\Node\Expr;
use PhpParser\Node\Name;
use PhpParser\Node\Stmt;
use PHPStan\Analyser\Scope;
use PHPStan\Reflection\ClassReflection;
use PHPStan\Reflection\ReflectionProvider;
use PHPStan\Rules\Rule;
use PHPStan\Rules\RuleErrorBuilder;

final class Judge implements Rule
{
    public function __construct(private ReflectionProvider $reflection) {}

    public function getNodeType(): string { return Node::class; }

    private static function rel(?string $file): ?string
    {
        if ($file === null || !str_starts_with($file, '/corpus/')) return null;
        return substr($file, strlen('/corpus/'));
    }

    private static function short(string $name): string
    {
        $at = strrpos($name, '\\');
        return $at === false ? $name : substr($name, $at + 1);
    }

    /** `file::Class` of a class, `outside`, or null when it is not known */
    private function classMeaning(ClassReflection $c): string
    {
        if ($c->isAnonymous()) return '';
        $file = self::rel($c->getFileName());
        return $file === null ? 'outside' : $file . '::' . self::short($c->getName());
    }

    /** The class whose code holds the method: the trait when a trait gives it */
    private function methodMeaning(ClassReflection $c, string $name, Scope $scope): string
    {
        if (!$c->hasMethod($name)) return '';
        $m = $c->getMethod($name, $scope);
        $declaring = $m->getDeclaringClass();
        if (method_exists($m, 'getDeclaringTrait') && $m->getDeclaringTrait() !== null) {
            $declaring = $m->getDeclaringTrait();
        }
        $native = $declaring->getNativeReflection();
        if ($native->hasMethod($m->getName())) {
            $real = $native->getMethod($m->getName());
            $file = self::rel($real->getFileName() ?: null);
            if ($file === null) return 'outside';
            $owner = self::short($real->getDeclaringClass()->getName());
            $method = strtolower($m->getName()) === '__construct' ? 'constructor' : $m->getName();
            return $file . '::' . $owner . '.' . $method;
        }
        return 'outside';
    }

    /** The file whose code is being read: a trait's own file, not that of a class using it */
    private static function codeFile(Scope $scope): ?string
    {
        if ($scope->isInTrait()) return self::rel($scope->getTraitReflection()->getFileName());
        return self::rel($scope->getFile());
    }

    private function outer(Scope $scope): string
    {
        $f = $scope->getFunction();
        if ($f === null) return '';
        $name = $f->getName();
        if (strtolower($name) === '__construct') $name = 'constructor';
        $c = $scope->isInTrait() ? $scope->getTraitReflection() : $scope->getClassReflection();
        if ($c !== null && method_exists($f, 'getDeclaringClass')) {
            if ($c->isAnonymous()) return '';
            return self::short($c->getName()) . '.' . $name;
        }
        return self::short($name);
    }

    private function fact(string $what, array $row, int $line): \PHPStan\Rules\IdentifierRuleError
    {
        return RuleErrorBuilder::message($what . "\t" . implode("\t", $row))->identifier('codemozo.fact')->line($line)->build();
    }

    private function ref(Scope $scope, Node $at, string $name, string $kind, array $meanings): \PHPStan\Rules\IdentifierRuleError
    {
        $meanings = array_values(array_unique(array_filter($meanings, fn($m) => $m !== null)));
        $meaning = in_array('', $meanings, true) || $meanings === [] ? '' : implode('|', $meanings);
        $line = $at->getStartLine();
        return $this->fact('REF', [self::codeFile($scope), $line, 0, $name, $kind, $this->outer($scope), $meaning], $line);
    }

    /** @return list<ClassReflection>|null The classes of an object, or null when the type is not known */
    private function classesOf(\PHPStan\Type\Type $type): ?array
    {
        $type = \PHPStan\Type\TypeCombinator::removeNull($type);
        if ($type instanceof \PHPStan\Type\MixedType || $type->isObject()->no() && $type->getObjectClassNames() === []) return null;
        $classes = $type->getObjectClassReflections();
        if ($classes === []) return null;
        return $classes;
    }

    private function className(Scope $scope, Name $name): ?ClassReflection
    {
        $resolved = $scope->resolveName($name);
        return $this->reflection->hasClass($resolved) ? $this->reflection->getClass($resolved) : null;
    }

    public function processNode(Node $node, Scope $scope): array
    {
        $file = self::rel($scope->getFile());
        if ($file === null) return [];
        $out = [];
        // ---- definitions
        if ($node instanceof Stmt\ClassLike && $node->name !== null && $node->namespacedName !== null) {
            $short = $node->name->toString();
            $out[] = $this->fact('DEF', [$file, $short, 'class', $node->name->getStartLine(), $node->getStartLine(), $node->getEndLine()], $node->getStartLine());
            if ($this->reflection->hasClass($node->namespacedName->toString())) {
                $c = $this->reflection->getClass($node->namespacedName->toString());
                $parents = array_merge($c->getParentClass() ? [$c->getParentClass()] : [], array_values($c->getImmediateInterfaces()), array_values($c->getTraits()));
                foreach ($parents as $p) {
                    $m = $this->classMeaning($p);
                    if ($m !== 'outside' && $m !== '') $out[] = $this->fact('BASE', [$file . '::' . $short, $m], $node->getStartLine());
                }
            }
            foreach ($node->getMethods() as $method) {
                $name = strtolower($method->name->toString()) === '__construct' ? 'constructor' : $method->name->toString();
                $out[] = $this->fact('DEF', [$file, $short . '.' . $name, 'function', $method->name->getStartLine(), $method->getStartLine(), $method->getEndLine()], $method->getStartLine());
            }
        } elseif ($node instanceof Stmt\Function_) {
            $out[] = $this->fact('DEF', [$file, $node->name->toString(), 'function', $node->name->getStartLine(), $node->getStartLine(), $node->getEndLine()], $node->getStartLine());
        }
        // ---- imports
        elseif ($node instanceof Stmt\Use_ || $node instanceof Stmt\GroupUse) {
            $prefix = $node instanceof Stmt\GroupUse ? $node->prefix->toString() . '\\' : '';
            foreach ($node->uses as $use) {
                $type = $use->type !== Stmt\Use_::TYPE_UNKNOWN ? $use->type : $node->type;
                $full = $prefix . $use->name->toString();
                if ($type === Stmt\Use_::TYPE_NORMAL) {
                    $m = $this->reflection->hasClass($full) ? $this->classMeaning($this->reflection->getClass($full)) : 'outside';
                } elseif ($type === Stmt\Use_::TYPE_FUNCTION) {
                    $f = new Name\FullyQualified($full);
                    $m = $this->reflection->hasFunction($f, null) ? (self::rel($this->reflection->getFunction($f, null)->getFileName()) . '::' . self::short($full)) : 'outside';
                    if (str_starts_with($m, '::')) $m = 'outside';
                } else {
                    continue;
                }
                $out[] = $this->ref($scope, $use, self::short($full), 'import', [$m]);
            }
        }
        // ---- calls
        elseif (($node instanceof Expr\MethodCall || $node instanceof Expr\NullsafeMethodCall) && $node->name instanceof Node\Identifier) {
            $name = $node->name->toString();
            $classes = $this->classesOf($scope->getType($node->var));
            $meanings = $classes === null ? [''] : array_map(fn($c) => $this->methodMeaning($c, $name, $scope), $classes);
            $out[] = $this->ref($scope, $node->name, $name, 'call', $meanings);
        } elseif ($node instanceof Expr\StaticCall && $node->name instanceof Node\Identifier) {
            $name = $node->name->toString();
            if ($node->class instanceof Name) {
                $c = $this->className($scope, $node->class);
                $meanings = [$c === null ? 'outside' : $this->methodMeaning($c, $name, $scope)];
                // `parent::__construct()` without a constructor in the parent's code
                if ($c !== null && strtolower($name) === '__construct' && $meanings === ['']) $meanings = [$this->classMeaning($c)];
            } else {
                $classes = $this->classesOf($scope->getType($node->class));
                $meanings = $classes === null ? [''] : array_map(fn($c) => $this->methodMeaning($c, $name, $scope), $classes);
            }
            $out[] = $this->ref($scope, $node->name, $name, 'call', $meanings);
        } elseif ($node instanceof Expr\New_ && $node->class instanceof Name) {
            $c = $this->className($scope, $node->class);
            $out[] = $this->ref($scope, $node->class, self::short($node->class->toString()), 'new', [$c === null ? 'outside' : $this->classMeaning($c)]);
        } elseif ($node instanceof Expr\FuncCall && $node->name instanceof Name) {
            $name = $node->name;
            if ($this->reflection->hasFunction($name, $scope)) {
                $f = $this->reflection->getFunction($name, $scope);
                $rel = self::rel($f->getFileName());
                $m = $rel === null ? 'outside' : $rel . '::' . self::short($f->getName());
            } else {
                $m = 'outside';
            }
            $out[] = $this->ref($scope, $node->name, self::short($name->toString()), 'call', [$m]);
        }
        return $out;
    }
}
