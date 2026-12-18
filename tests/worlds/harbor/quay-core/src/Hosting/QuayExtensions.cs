using System;
using Microsoft.Extensions.DependencyInjection;

namespace Harbor.Quay.Hosting;

public static class QuayExtensions
{
    public static IServiceCollection AddQuay(this IServiceCollection services, Action<QuayOptions> configure)  // => ref src/Hosting/QuayOptions.cs::QuayOptions
    {
        var options = new QuayOptions();  // => call src/Hosting/QuayOptions.cs::QuayOptions
        configure(options);
        return services;
    }

    public static Barge Moor(this Barge barge) => barge;  // => ref src/Barge.cs::Barge

    public static IServiceCollection AddDock(this IServiceCollection services)
    {
        return services.AddQuay(o => o.Register("dock"));  // => call ::QuayExtensions.AddQuay; call src/Hosting/QuayOptions.cs::QuayOptions.Register
    }
}
