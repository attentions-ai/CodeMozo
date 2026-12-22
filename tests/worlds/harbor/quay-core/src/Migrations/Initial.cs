using Microsoft.EntityFrameworkCore.Migrations;

namespace Harbor.Quay.Migrations;

public partial class Initial : Migration
{
    protected override void Up(MigrationBuilder migrationBuilder)
    {
        migrationBuilder.CreateTable(name: "Logs", columns: table => new { Id = table.Column<int>(nullable: false) },
            constraints: table => { table.ForeignKey(name: "FK_Logs_Barges", column: x => x.Id, principalTable: "Barges"); });  // => relation src/Barge.cs::Barge
        migrationBuilder.AddColumn<int>(name: "Depth", table: "berthings", schema: "quay", nullable: true);  // => table src/Data/Berthing.cs::Berthing
        migrationBuilder.Sql("UPDATE bollard_register SET Id = Id");  // => table src/Data/BollardConfiguration.cs::Bollard; column src/Data/BollardConfiguration.cs::Bollard.Id
        migrationBuilder.Sql("SELECT count(*) FROM Logs");  // => table ::Logs
        migrationBuilder.Sql("UPDATE hawser_log SET Length = 1");  // => table src/Data/Hawser.cs::Hawser; column src/Data/Hawser.cs::Hawser.Length
        migrationBuilder.Sql("DELETE FROM quay.fender_log");  // => table src/Data/Hawser.cs::Fender
        migrationBuilder.Sql("DELETE FROM capstan_log");  // => table src/Data/Hawser.cs::Capstan
        migrationBuilder.Sql("DELETE FROM windlass_log");
        migrationBuilder.Sql("UPDATE quay.berthings SET berth_no = 1 WHERE Label IS NULL");  // => column src/Data/Berthing.cs::Berthing.Number; table src/Data/Berthing.cs::Berthing
    }
}
