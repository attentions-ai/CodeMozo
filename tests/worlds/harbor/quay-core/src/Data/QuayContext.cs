using Microsoft.EntityFrameworkCore;

namespace Harbor.Quay.Data;

// The database of the quay. Entity Framework names each table after its DbSet.
public class QuayContext : DbContext
{
    public DbSet<Barge> Barges { get; set; }  // => ref src/Barge.cs::Barge
    public DbSet<Berthing> Berthings { get; set; }  // => ref src/Data/Berthing.cs::Berthing

    // The context can name the table of an entity itself, in three ways.
    protected override void OnModelCreating(ModelBuilder modelBuilder)
    {
        modelBuilder.Entity<Hawser>().ToTable("hawser_log");  // => ref src/Data/Hawser.cs::Hawser
        modelBuilder.Entity<Fender>(b =>  // => ref src/Data/Hawser.cs::Fender
        {
            b.ToTable("fender_log", "quay");
        });
        // A snapshot that the tools write names the entity in text, with its namespace.
        modelBuilder.Entity("Harbor.Quay.Data.Capstan", b =>
        {
            b.ToTable("capstan_log");
        });
        // No class of the code has this name.
        modelBuilder.Entity("Harbor.Quay.Data.Windlass", b =>
        {
            b.ToTable("windlass_log");
        });
    }
}
