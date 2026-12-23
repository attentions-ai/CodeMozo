# The PHP judge: PHPStan at level 0, with a rule (Judge.php) that writes what each call means. PHPStan
# reads the code with static reflection. judge.neon loads no bootstrap or autoload file of the code it
# reads, so none of that code runs. Composer installs only PHPStan, with scripts and plugins off.
# The code must be mounted at /corpus: judge.neon and Judge.php use that path.
# Build: docker build -t codemozo-judge-php judges/php
FROM php:8.3-cli
COPY --from=composer:2 /usr/bin/composer /usr/bin/composer
WORKDIR /judge
RUN apt-get update && apt-get install -y --no-install-recommends unzip && rm -rf /var/lib/apt/lists/* && composer require --no-interaction --no-scripts --no-plugins phpstan/phpstan:^2.1 && rm -rf /root/.composer
COPY Judge.php judge.neon run.php /judge/
ENTRYPOINT ["php", "-d", "memory_limit=8G", "/judge/run.php"]
