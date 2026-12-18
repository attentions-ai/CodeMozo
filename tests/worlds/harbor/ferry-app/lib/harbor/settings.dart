import 'dart:io';

/// How many decks a ferry opens
int decks() => int.parse(Platform.environment['FERRY_DECKS'] ?? '2');  // => setting .env::FERRY_DECKS

bool hasRoute() => Platform.environment.containsKey('FERRY_ROUTE');  // => setting .env::FERRY_ROUTE

/// A setting that no file of the world gives
String home() => Platform.environment['HOME'] ?? '/';

/// A value given when the code is compiled, not a setting of the environment
const name = String.fromEnvironment('FERRY_NAME');
