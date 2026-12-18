using Microsoft.EntityFrameworkCore;

namespace Harbor.Quay.Data;

public class Bollard
{
    public int Id { get; set; }
}

// A configuration names the table of its entity, before anything else.
public class BollardConfiguration : IEntityTypeConfiguration<Bollard>  // => ref ::Bollard
{
    public void Configure(EntityTypeBuilder<Bollard> builder)  // => ref ::Bollard
    {
        builder.ToTable("bollard_register");
    }
}
