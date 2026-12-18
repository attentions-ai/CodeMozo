Describe "Capstan" {
    BeforeAll {
        function Get-Slack { 1 }
    }
    It "pays out" {
        function Get-Turn { 2 }
        Get-Turn  # => call ::Get-Turn
        Get-Slack  # => call ::Get-Slack
    }
    It "holds" {
        Get-Turn  # ??
    }
}
