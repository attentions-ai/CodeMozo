using Harbor.Quay.Hosting;
using Microsoft.Extensions.DependencyInjection;
using Quay.Api;

var services = new ServiceCollection();
services.AddQuay(o => o.Register("north"));  // => ref ::services; call quay-core:src/Hosting/QuayExtensions.cs::QuayExtensions.AddQuay; call quay-core:src/Hosting/QuayOptions.cs::QuayOptions.Register

var mooring = services.BuildServiceProvider().GetRequiredService<Mooring>();  // => ref ::services; ref src/Quay.Api/Mooring.cs::Mooring
mooring.Find("north")?.Sail().Log();  // => ref ::mooring; call src/Quay.Api/Mooring.cs::Mooring.Find; call quay-core:src/Barge.cs::Barge.Sail; call quay-core:src/Tide.cs::Tide.Log
