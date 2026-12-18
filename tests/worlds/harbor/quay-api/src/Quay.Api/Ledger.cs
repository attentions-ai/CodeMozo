namespace Quay.Api;

// Raw SQL on the tables of quay-core's models: this repository uses those models, so it uses that
// database.
public class Ledger
{
    public string Count() => "SELECT count(*) FROM Barges";  // => table quay-core:src/Barge.cs::Barge
}
