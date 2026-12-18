using Microsoft.EntityFrameworkCore;

namespace Harbor.Quay.Data;

// The database of the quay. Entity Framework names each table after its DbSet.
public class QuayContext : DbContext
{
    public DbSet<Barge> Barges { get; set; }  // => ref src/Barge.cs::Barge
    public DbSet<Berthing> Berthings { get; set; }  // => ref src/Data/Berthing.cs::Berthing
}
