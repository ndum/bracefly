class Harbor extends Place {
    String name
    private List<Tide> rows = []
    def depth = 3
    static Harbor of(String name) { new Harbor(name: name) }
    List<Tide> tides(int days = 3) { rows }
}
def draw(rows, color) { }
