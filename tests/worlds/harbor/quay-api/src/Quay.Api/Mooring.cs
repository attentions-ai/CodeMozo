using System.Collections.Generic;
using System.Linq;
using Harbor.Quay.Hosting;
using Quay.Time;
using static Harbor.Quay.Guard;  // => import quay-core:src/Guard.cs::Guard
using Book = Harbor.Quay.Logbook;  // => import quay-core:src/Logbook.cs::Logbook

namespace Quay.Api;

[Audited]  // => call quay-core:src/AuditedAttribute.cs::AuditedAttribute
public class Mooring : IMooring  // => inherits quay-core:src/IMooring.cs::IMooring
{
    private readonly List<Barge> barges = new();  // => ref quay-core:src/Barge.cs::Barge
    private readonly Logbook<Barge> log = new();  // => ref quay-core:src/Logbook.cs::Logbook; ref quay-core:src/Barge.cs::Barge; call quay-core:src/Logbook.cs::Logbook
    private readonly Hoist hoist = new();  // => ref quay-core:src/Hoist.Lock.cs::Hoist; call quay-core:src/Hoist.Lock.cs::Hoist

    public Barge Find(string name)  // => ref quay-core:src/Barge.cs::Barge; overrides quay-core:src/IMooring.cs::IMooring.Find
    {
        NotNull(name);  // => call quay-core:src/Guard.cs::Guard.NotNull
        return barges.Where(b => b.Ready).First(b => b.Name == name).Moor();  // => call quay-core:src/Hosting/QuayExtensions.cs::QuayExtensions.Moor; field ::Mooring.barges; field quay-core:src/Barge.cs::Barge.Ready; field quay-core:src/Hull.cs::Hull.Name
    }

    public Tide Leave(Hull hull)  // => ref quay-core:src/Tide.cs::Tide; ref quay-core:src/Hull.cs::Hull
    {
        if (hull is Barge barge)  // => ref quay-core:src/Barge.cs::Barge
        {
            hoist.Raise(barge);  // => call quay-core:src/Hoist.cs::Hoist.Raise; field ::Mooring.hoist
            log.Add(barge);  // => call quay-core:src/Logbook.cs::Logbook.Add; field ::Mooring.log
            return barge.Sail();  // => call quay-core:src/Barge.cs::Barge.Sail
        }
        Book.Empty();  // => call quay-core:src/Logbook.cs::Logbook.Empty
        return null;
    }

    public long Stamp() => Gauge.Now();  // => call src/Quay.Clock/Gauge.cs::Gauge.Now
}
