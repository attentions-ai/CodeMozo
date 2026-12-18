using Microsoft.Extensions.Configuration;

namespace Quay.Api;

// .NET finds a setting by its sections, in any case, in appsettings.json and in the settings
// of the process, where `Berths__Depth` is `Berths:Depth`.
public class BerthSettings
{
    private readonly IConfiguration _config;

    public BerthSettings(IConfiguration config)
    {
        _config = config;  // => field src/Quay.Api/BerthSettings.cs::BerthSettings._config
    }

    public string? Count() => _config["Berths:Count"];  // => field src/Quay.Api/BerthSettings.cs::BerthSettings._config; setting src/Quay.Api/appsettings.json::Berths:Count

    public int Depth() => _config.GetValue<int>("berths:depth");  // => field src/Quay.Api/BerthSettings.cs::BerthSettings._config; setting .env::Berths__Depth

    public string? FirstHost() => _config.GetSection("Berths")["Hosts:0"];  // => field src/Quay.Api/BerthSettings.cs::BerthSettings._config; setting src/Quay.Api/appsettings.json::Berths:Hosts:0

    public string? Mode()
    {
        var tides = _config.GetSection("Tides");  // => field src/Quay.Api/BerthSettings.cs::BerthSettings._config
        return tides.GetSection("Mode").Value;  // => setting src/Quay.Api/appsettings.json::Tides:Mode
    }

    public string? Db() => _config.GetConnectionString("Quay");  // => field src/Quay.Api/BerthSettings.cs::BerthSettings._config; setting src/Quay.Api/appsettings.json::ConnectionStrings:Quay

    public string? Unset() => _config["Berths:Unset"];  // => field src/Quay.Api/BerthSettings.cs::BerthSettings._config
}

public static class QuayHost
{
    public static string? Name(string[] args)
    {
        var builder = WebApplication.CreateBuilder(args);
        return builder.Configuration["Harbor:Name"];  // => setting src/Quay.Api/appsettings.json::Harbor:Name
    }
}
