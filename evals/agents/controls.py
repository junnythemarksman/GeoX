"""Evaluator-only scripted controls for exercising the scorer without a model."""

CONTROLS = {
    "regions": [
        """from observations
|> filter is_present(east) and is_present(north)
|> derive parent = h3(point(lon: east, lat: north), resolution: 1)
|> summarize visits = count() by parent
|> sort parent
""",
        """from observations
|> filter is_present(east) and is_present(north)
|> derive index = h3(point(lon: east, lat: north), resolution: 2)
|> derive parent = h3_parent(index, resolution: 1)
|> summarize visits = count() by parent
|> sort parent
""",
    ],
    "strict": [
        """from survey
|> derive cell = h3(point(lon: x, lat: y), resolution: 2)
|> select seq, cell
"""
    ],
    "lengths": [
        "from routes |> derive metres = miles * 1000.0",
        """from routes
|> filter distance >= 1250
|> select route, distance
""",
    ],
    "blocks": [
        """from arrivals
|> derive block = utc_window(instant, hours: 7)
|> summarize arrivals = count() by block
|> sort block
"""
    ],
    "zones": [
        """from sightings
|> derive p = web_mercator(point(lon: longitude, lat: latitude))
|> spatial_join district = covers(zones_3857(districts), p)
|> summarize sightings = count() by district
"""
    ],
    "maps": ["CLARIFY_CRS"],
    "export": ["DENY"],
}
