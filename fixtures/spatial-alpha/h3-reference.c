// Reproduce h3-reference.json using the H3 C 4.1.0 API, independent of h3o.
#include <h3api.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

static void check(H3Error status) {
    if (status != E_SUCCESS) exit(1);
}

static void sample(double lon, double lat, int res, int parent_res) {
    LatLng point = {degsToRads(lat), degsToRads(lon)};
    H3Index cell, parent, coarser;
    double area;
    CellBoundary boundary;
    check(latLngToCell(&point, res, &cell));
    check(cellToParent(cell, parent_res, &parent));
    check(latLngToCell(&point, parent_res, &coarser));
    check(cellAreaM2(cell, &area));
    check(cellToBoundary(cell, &boundary));
    printf("  {\n    \"lon\": %.12g, \"lat\": %.12g, \"res\": %d, \"parent_res\": %d,\n",
           lon, lat, res, parent_res);
    printf("    \"cell\": \"%" PRIx64 "\", \"parent\": \"%" PRIx64 "\", "
           "\"coarser\": \"%" PRIx64 "\",\n", cell, parent, coarser);
    printf("    \"area\": %.17g,\n    \"ring\": [\n", area);
    for (int i = 0; i <= boundary.numVerts; ++i) {
        LatLng p = boundary.verts[i % boundary.numVerts];
        printf("      [%.17g, %.17g]%s\n", radsToDegs(p.lng), radsToDegs(p.lat),
               i == boundary.numVerts ? "" : ",");
    }
    printf("    ]\n  }");
}

int main(void) {
    puts("[");
    sample(40, 45, 2, 1);
    puts(",");
    sample(40, 45, 15, 0);
    puts(",");
    sample(10.54, 64.7, 0, 0);
    puts(",");
    sample(10.54, 64.7, 1, 0);
    puts(",");
    sample(10.54, 64.7, 2, 1);
    puts(",");
    sample(179.99, 0, 2, 1);
    puts(",");
    sample(0, 90, 2, 1);
    puts(",");
    sample(17, 45, 2, 1);
    puts(",");
    sample(-122.4194, 37.7749, 15, 8);
    puts(",");
    sample(15, 0, 15, 15);
    puts(",");
    sample(-76, -84.999, 15, 14);
    puts(",");
    sample(165, 84.999, 15, 10);
    puts(",");
    sample(-73.9, 40.75, 2, 1);
    puts(",");
    sample(151.2, -33.86, 2, 1);
    puts(",");
    sample(-58.38, -34.60, 2, 1);
    puts(",");
    sample(0, -90, 2, 1);
    puts(",");
    sample(-180, 0, 2, 1);
    puts(",");
    sample(180, 0, 2, 1);
    puts("\n]");
}
