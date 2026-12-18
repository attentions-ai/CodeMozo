namespace Quay.Api;

public static class TideClock
{
    public static string? Hour() => Environment.GetEnvironmentVariable("TIDE_HOUR");  // => setting .env::TIDE_HOUR

    public static string? Name() => System.Environment.GetEnvironmentVariable("TIDE_NAME");  // => setting .env::TIDE_NAME

    public static string? Unset() => Environment.GetEnvironmentVariable("TIDE_UNSET");
}
