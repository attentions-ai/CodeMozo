using Microsoft.Extensions.Configuration;

namespace Quay.Clock;

// Quay.Api refers to this project, so its settings reach this code when Quay.Api runs. Quay.Aft
// does not, so its own Berths:Count does not.
public static class ClockSettings
{
    public static string? Berths(IConfiguration config) => config["Berths:Count"];  // => setting src/Quay.Api/appsettings.json::Berths:Count
}
