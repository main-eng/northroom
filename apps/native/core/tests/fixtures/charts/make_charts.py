# Writes the chart fixtures with two writers independent of Northroom's reader:
#   xlsxwriter.xlsx  XlsxWriter, which keeps each series' values in the chart as Excel does
#                    (c:numCache, c:strCache) and anchors charts between two cells: a line, a
#                    column and a pie chart beside a year of numbers, and on a second sheet a
#                    stacked area, a bar chart across, a doughnut and a scatter chart, one series
#                    with a colour of its own.
#   openpyxl.xlsx    openpyxl, which keeps only each series' reference and anchors a chart from
#                    one cell at a size of its own: a column chart, a stacked column chart and a
#                    line chart that names no colours.
# Run: uv run --with xlsxwriter --with openpyxl python make_charts.py <folder>
import sys, os
import xlsxwriter
import openpyxl
from openpyxl.chart import BarChart, LineChart, Reference

folder = sys.argv[1]
months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
revenue = [182, 195, 210, 204, 231, 248, 262, 255, 271, 290, 304, 333]
costs = [150, 152, 160, 171, 175, 181, 190, 188, 196, 205, 214, 229]
segments = [("Clinics", 1310), ("Hospitals", 920), ("Pharmacies", 540), ("Labs", 215)]

book = xlsxwriter.Workbook(os.path.join(folder, "xlsxwriter.xlsx"))
bold = book.add_format({"bold": True})
money = book.add_format({"num_format": "$#,##0"})
summary = book.add_worksheet("Summary")
summary.write_row(0, 0, ["Month", "Revenue", "Costs", "Profit"], bold)
for row, (month, made, spent) in enumerate(zip(months, revenue, costs), 1):
    summary.write(row, 0, month)
    summary.write(row, 1, made * 1000, money)
    summary.write(row, 2, spent * 1000, money)
    summary.write_formula(row, 3, f"=B{row + 1}-C{row + 1}", money, (made - spent) * 1000)
summary.write_row(15, 0, ["Segment", "Revenue"], bold)
for row, (segment, made) in enumerate(segments, 16):
    summary.write(row, 0, segment)
    summary.write(row, 1, made * 1000, money)

line = book.add_chart({"type": "line"})
for column, name in [("B", "Revenue"), ("C", "Costs")]:
    line.add_series({
        "name": f"=Summary!${column}$1",
        "categories": "=Summary!$A$2:$A$13",
        "values": f"=Summary!${column}$2:${column}$13",
    })
line.set_title({"name": "Revenue and costs"})
line.set_y_axis({"num_format": "$#,##0", "major_gridlines": {"visible": True}})
line.set_legend({"position": "bottom"})
line.set_size({"width": 448, "height": 220})
summary.insert_chart("F1", line)

columns = book.add_chart({"type": "column"})
columns.add_series({
    "name": "=Summary!$D$1",
    "categories": "=Summary!$A$2:$A$13",
    "values": "=Summary!$D$2:$D$13",
    "fill": {"color": "#2E7D5B"},
})
columns.set_title({"name": "Profit by month"})
columns.set_legend({"none": True})
columns.set_size({"width": 448, "height": 220})
summary.insert_chart("F13", columns)

pie = book.add_chart({"type": "pie"})
pie.add_series({
    "name": "Revenue by segment",
    "categories": "=Summary!$A$17:$A$20",
    "values": "=Summary!$B$17:$B$20",
})
pie.set_title({"name": "Revenue by segment"})
pie.set_legend({"position": "right"})
pie.set_size({"width": 384, "height": 220})
summary.insert_chart("M1", pie)

more = book.add_worksheet("More charts")
more.write_row(0, 0, ["Quarter", "Online", "Stores", "Partners"], bold)
quarters = [("Q1", 40, 55, 12), ("Q2", 48, 51, 15), ("Q3", 61, 49, 18), ("Q4", 75, 58, 22)]
for row, values in enumerate(quarters, 1):
    more.write_row(row, 0, values)
more.write_row(6, 0, ["Ad spend", "Signups"], bold)
for row, (spend, signups) in enumerate([(1.2, 140), (2.0, 210), (2.6, 260), (3.1, 300), (4.4, 390), (5.0, 410)], 7):
    more.write_row(row, 0, [spend, signups])

def quarterly(kind, title, anchor, **options):
    chart = book.add_chart(dict({"type": kind}, **options))
    for column in "BCD":
        chart.add_series({
            "name": f"='More charts'!${column}$1",
            "categories": "='More charts'!$A$2:$A$5",
            "values": f"='More charts'!${column}$2:${column}$5",
        })
    chart.set_title({"name": title})
    chart.set_size({"width": 384, "height": 220})
    more.insert_chart(anchor, chart)

quarterly("area", "Sales by channel", "F1", subtype="stacked")
quarterly("bar", "Channels by quarter", "F13")
doughnut = book.add_chart({"type": "doughnut"})
doughnut.add_series({
    "name": "Q4",
    "categories": "='More charts'!$B$1:$D$1",
    "values": "='More charts'!$B$5:$D$5",
})
doughnut.set_title({"name": "Q4 by channel"})
doughnut.set_size({"width": 320, "height": 220})
more.insert_chart("M1", doughnut)
scatter = book.add_chart({"type": "scatter"})
scatter.add_series({
    "name": "Signups",
    "categories": "='More charts'!$A$8:$A$13",
    "values": "='More charts'!$B$8:$B$13",
})
scatter.set_title({"name": "Signups by ad spend"})
scatter.set_x_axis({"name": "Ad spend ($k)"})
scatter.set_legend({"none": True})
scatter.set_size({"width": 320, "height": 220})
more.insert_chart("M13", scatter)
book.close()

book = openpyxl.Workbook()
sheet = book.active
sheet.title = "Sales"
sheet.append(["Month", "North", "South"])
for month, north, south in zip(months[:6], [12, 15, 14, 18, 21, 24], [9, 11, 13, 12, 16, 15]):
    sheet.append([month, north, south])
data = Reference(sheet, min_col=2, min_row=1, max_col=3, max_row=7)
names = Reference(sheet, min_col=1, min_row=2, max_row=7)
for anchor, grouping, title in [("E2", None, "Sales by region"), ("E18", "stacked", "Sales together")]:
    chart = BarChart()
    if grouping:
        chart.grouping = grouping
        chart.overlap = 100
    chart.title = title
    chart.add_data(data, titles_from_data=True)
    chart.set_categories(names)
    sheet.add_chart(chart, anchor)
trend = LineChart()
trend.title = "North"
trend.add_data(Reference(sheet, min_col=2, min_row=1, max_row=7), titles_from_data=True)
trend.set_categories(names)
sheet.add_chart(trend, "N2")
book.save(os.path.join(folder, "openpyxl.xlsx"))
