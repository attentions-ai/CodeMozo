using System.ComponentModel.DataAnnotations.Schema;

namespace Harbor.Quay.Data;

// [Table] names the table, before the name of its DbSet.
[Table("berthings", Schema = "quay")]
public class Berthing
{
    public int Id { get; set; }

    [Column("berth_no")]
    public int Number { get; set; }

    [NotMapped]
    public string Label { get; set; }
}
